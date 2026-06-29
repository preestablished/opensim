//! The discrete time loop and the M1 synchronous step model.
//!
//! [`run`] is the library's top-level entry: given a validated [`Diagram`] and
//! [`RunParams`], it plays the run and returns a [`RunResult`]. It orchestrates
//! the other pieces — [`crate::nodes`] (per-node snapshot/stage/commit),
//! [`crate::flow`] (flow-rate resolution via sim-expression), [`crate::rng`] /
//! [`crate::env`] (the injected PRNG and environment), and [`crate::result`]
//! (the recorder) — without re-deriving any of their semantics.
//!
//! The model is the directly-observable subset of `sim-spec/docs/contract-m1.md`
//! §2. Each run is built from fresh state (a new node-state map and a freshly
//! seeded PRNG), so dice-bearing labels are reproducible from their seed.
//!
//! - **Step 0** is the initial state: nothing fires; each `showInChart` node's
//!   baseline value is recorded (a pool's initial `resources["default"]`, or a
//!   register's formula evaluated against that initial pool snapshot).
//! - **Each executed step `t` in `1..=steps`** runs the synchronous cycle:
//!   *snapshot* the current pool values, evaluate passive registers from that
//!   snapshot, resolve eligibility (automatic sources, drains, converters, and
//!   delays fire), *stage* each source's accepted units onto its target pool and
//!   each pull out of its origin pool (writes are staged, never observed
//!   mid-step), resolve converter production and delay releases, *commit* the
//!   staged deltas, apply post-commit state modifiers, then *record* each
//!   `showInChart` node's value.
//!
//! State modifiers use each origin pool's resource-commit deltaS for the just
//! finished step. Node modifiers apply directly after resource commit and before
//! recording/end-condition checks, bypassing inbound capacity rules while still
//! clamping negative results at zero. Label modifiers update the fixed integer
//! rate stored for their target resource connection after the current commit, so
//! their effect has one-step latency. Modifier application itself does not call
//! `sim-expression` flow-rate evaluation and consumes no PRNG draws.
//!
//! A recorded series therefore has exactly `steps + 1` entries (indices
//! `0..=steps`). All arithmetic is integer.

use std::collections::{BTreeMap, BTreeSet};

use serde::Deserialize;

use crate::condition::resolve_condition;
use crate::env::SnapshotEnv;
use crate::error::EngineError;
use crate::flow::resolve_flow_rate;
use crate::formula::resolve_formula;
use crate::model::{ConnectionKind, Diagram, OverflowAction};
use crate::modifier::{apply_modifier, resolve_modifier};
use crate::nodes::NodeState;
use crate::result::{BatchResult, RunRecorder, RunResult};
use crate::rng::SeededRng;
use crate::trigger::resolve_trigger;
use sim_expression::{FlowRate, Modifier, Rng, TriggerKind};

/// Parameters for one run, matching the frozen adapter-input `run` block
/// (`sim-spec/docs/contract-m1.md` §4).
///
/// `mode` must be `"quick"` (the only M1 mode); `seed` and `steps` are `u64` to
/// match the contract. The object is closed (`deny_unknown_fields`).
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RunParams {
    /// Run mode; only `"quick"` is legal in M1.
    pub mode: String,
    /// PRNG seed used by dice-bearing labels.
    pub seed: u64,
    /// Number of executed steps `N`; the recorded series has `N + 1` entries.
    pub steps: u64,
}

/// Parameters for a deterministic Monte Carlo batch.
///
/// `seed` is the base seed used only to derive per-iteration quick-run seeds.
/// The object is closed (`deny_unknown_fields`).
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MultiRunParams {
    /// Base seed for deriving the ordered per-iteration seed stream.
    pub seed: u64,
    /// Number of executed steps `N`; every row has `N + 1` entries.
    pub steps: u64,
    /// Number of independent quick-run iterations. Must be at least 1.
    pub iterations: u64,
}

/// Play a run over a validated diagram, producing its per-charted-node series.
///
/// `diagram` is assumed already validated (e.g. by [`crate::load`]): each
/// connection and state endpoint is one of the supported M1 pairs.
/// Returns [`EngineError::Validation`] if `mode` is not `"quick"`, or
/// [`EngineError::Flow`] if a flow-rate label cannot be resolved.
pub fn run(diagram: &Diagram, params: RunParams) -> Result<RunResult, EngineError> {
    // M1 supports only the "quick" headless mode.
    if params.mode != "quick" {
        return Err(EngineError::Validation(vec![format!(
            "run.mode must be \"quick\", got {:?}",
            params.mode
        )]));
    }

    // Fresh per-run state (this is the "reset"): a node-state map keyed by id and
    // a freshly seeded PRNG shared by every flow-rate evaluation in fixed order.
    let mut node_states: BTreeMap<String, NodeState> = diagram
        .nodes
        .iter()
        .map(|n| (n.id().to_string(), NodeState::from_model(n)))
        .collect();
    let mut rng = SeededRng::new(params.seed);

    // The recorded set is exactly the showInChart nodes (M1: pools/registers),
    // deduplicated: a malformed diagram with duplicate node ids must not record a
    // charted id more than once per step, which would violate the N+1
    // series-length contract. load() now rejects duplicate ids
    // (validate::check_unique_node_ids), so this is defense-in-depth for any
    // caller that builds a Diagram without going through load(). Collecting
    // through a BTreeSet also fixes the recorded order.
    let charted_ids: Vec<String> = diagram
        .nodes
        .iter()
        .filter(|n| n.show_in_chart())
        .map(|n| n.id().to_string())
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();
    let mut recorder = RunRecorder::new(charted_ids.iter().cloned());
    let mut flow_order: Vec<usize> = (0..diagram.connections.len()).collect();
    flow_order.retain(|&index| diagram.connections[index].kind == ConnectionKind::Resource);
    flow_order.sort_by(|&left, &right| {
        let left_conn = &diagram.connections[left];
        let right_conn = &diagram.connections[right];
        left_conn
            .origin_id
            .as_bytes()
            .cmp(right_conn.origin_id.as_bytes())
            .then_with(|| left_conn.id.as_bytes().cmp(right_conn.id.as_bytes()))
    });
    let (modifier_bindings, mut evolving_label_rates) = build_modifier_bindings(diagram)?;
    let trigger_bindings = build_trigger_bindings(diagram)?;
    let register_bindings = build_register_bindings(diagram);
    let trigger_origin_inputs: BTreeMap<String, String> = trigger_bindings
        .iter()
        .map(|binding| {
            (
                binding.origin_input_connection_id.clone(),
                binding.origin_pool_id.clone(),
            )
        })
        .collect();
    let passive_drain_ids: BTreeSet<String> = diagram
        .nodes
        .iter()
        .filter(|node| node.is_passive_drain())
        .map(|node| node.id().to_string())
        .collect();
    let converter_outputs: BTreeMap<String, String> = diagram
        .connections
        .iter()
        .filter(|conn| {
            matches!(
                node_states.get(conn.origin_id.as_str()),
                Some(NodeState::Converter(_))
            )
        })
        .map(|conn| (conn.origin_id.clone(), conn.target_id.clone()))
        .collect();
    let delay_outputs = build_delay_outputs(diagram, &node_states)?;
    let activators = activators_by_target(diagram, &node_states);
    let mut end_conditions: Vec<EndConditionBinding> = diagram
        .nodes
        .iter()
        .filter(|node| node.is_end_condition())
        .map(|node| {
            let conn = diagram
                .connections
                .iter()
                .find(|conn| {
                    conn.kind == ConnectionKind::State && conn.target_id.as_str() == node.id()
                })
                .expect("validated endCondition has one inbound state connection");
            EndConditionBinding {
                end_condition_id: node.id().to_string(),
                origin_node_id: conn.origin_id.clone(),
                label: conn.label.clone(),
            }
        })
        .collect();
    end_conditions.sort_by(|left, right| {
        left.end_condition_id
            .as_bytes()
            .cmp(right.end_condition_id.as_bytes())
    });
    let mut end_condition_id = None;

    // Step 0: baseline, no firing.
    let initial_snapshot = pool_snapshot(&node_states);
    evaluate_registers(
        &register_bindings,
        &initial_snapshot,
        &mut node_states,
        diagram.default_die,
    )?;
    for id in &charted_ids {
        recorder.record(id, charted_value(&node_states, id));
    }

    // Executed steps 1..=steps.
    for _t in 1..=params.steps {
        // Snapshot start-of-step values for the evaluation environment. Reads
        // (flow-rate evaluation) come from this snapshot; staged writes below do
        // not perturb it, so all evaluations within the step see one view.
        let mut snapshot = pool_snapshot(&node_states);
        let register_values = evaluate_registers(
            &register_bindings,
            &snapshot,
            &mut node_states,
            diagram.default_die,
        )?;
        snapshot.extend(register_values);
        let env = SnapshotEnv::new(&snapshot, diagram.default_die);
        let inhibited = inhibited_nodes(&activators, &snapshot)?;
        let mut trigger_origin_satisfied = BTreeMap::<String, bool>::new();

        // Eligibility + stage. Source origins push into pools; pool origins are
        // pull requests from drains or target pools. Availability and free
        // capacity are read from `snapshot`, never from staged writes.
        for &conn_index in &flow_order {
            let conn = &diagram.connections[conn_index];
            if resource_connection_is_inhibited(conn, &node_states, &inhibited) {
                continue;
            }
            if matches!(
                node_states.get(conn.origin_id.as_str()),
                Some(NodeState::Delay(_))
            ) {
                continue;
            }
            let rate = resource_flow_rate(conn, &evolving_label_rates, &env, &mut rng)?;
            match node_states.get(conn.origin_id.as_str()) {
                Some(NodeState::Source(s)) => {
                    let requested = match rate {
                        FlowRate::Fixed(rate) => s.emit(u64::try_from(rate).unwrap_or(0)),
                        FlowRate::All => 0,
                        _ => 0,
                    };
                    let units =
                        requested.min(free_space(&node_states, &snapshot, conn.target_id.as_str()));
                    if let Some(NodeState::Pool(p)) = node_states.get_mut(conn.target_id.as_str()) {
                        p.stage_inbound(units);
                    }
                }
                Some(NodeState::Pool(_)) => {
                    let available = snapshot.get(conn.origin_id.as_str()).copied().unwrap_or(0);
                    let requested = match rate {
                        FlowRate::Fixed(rate) => u64::try_from(rate).unwrap_or(0).min(available),
                        FlowRate::All => available,
                        _ => 0,
                    };
                    match node_states.get(conn.target_id.as_str()) {
                        Some(NodeState::Drain(_)) => {
                            if passive_drain_ids.contains(conn.target_id.as_str()) {
                                continue;
                            }
                            if let Some(NodeState::Pool(origin)) =
                                node_states.get_mut(conn.origin_id.as_str())
                            {
                                origin.stage_outbound(requested);
                            }
                        }
                        Some(NodeState::Converter(_)) => {
                            if let FlowRate::Fixed(rate) = rate {
                                let input_rate = u64::try_from(rate).unwrap_or(0);
                                let pulled = if input_rate == 0 {
                                    0
                                } else {
                                    input_rate.min(available)
                                };
                                if let Some(NodeState::Pool(origin)) =
                                    node_states.get_mut(conn.origin_id.as_str())
                                {
                                    origin.stage_outbound(pulled);
                                }
                                if let Some(NodeState::Converter(converter)) =
                                    node_states.get_mut(conn.target_id.as_str())
                                {
                                    converter.stage_input_rate(input_rate);
                                    converter.accept_pulled(pulled);
                                }
                            }
                        }
                        Some(NodeState::Delay(_)) => {
                            if let FlowRate::Fixed(rate) = rate {
                                let input_rate = u64::try_from(rate).unwrap_or(0);
                                let admitted = input_rate.min(available);
                                if let Some(NodeState::Pool(origin)) =
                                    node_states.get_mut(conn.origin_id.as_str())
                                {
                                    origin.stage_outbound(admitted);
                                }
                                if let Some(NodeState::Delay(delay)) =
                                    node_states.get_mut(conn.target_id.as_str())
                                {
                                    delay.stage_admit(admitted);
                                }
                            }
                        }
                        Some(NodeState::Pool(target_state)) => {
                            let accepted = requested.min(free_space_for_pool(
                                target_state,
                                &snapshot,
                                conn.target_id.as_str(),
                            ));
                            if let Some(origin_pool_id) =
                                trigger_origin_inputs.get(conn.id.as_str())
                            {
                                let satisfied = match rate {
                                    FlowRate::Fixed(rate) => {
                                        accepted == u64::try_from(rate).unwrap_or(0)
                                    }
                                    FlowRate::All => accepted == available,
                                    _ => false,
                                };
                                trigger_origin_satisfied.insert(origin_pool_id.clone(), satisfied);
                            }
                            let origin_loss = match target_state.overflow_action() {
                                Some(OverflowAction::Drain) => requested,
                                Some(OverflowAction::Block) | None => accepted,
                            };
                            if let Some(NodeState::Pool(origin)) =
                                node_states.get_mut(conn.origin_id.as_str())
                            {
                                origin.stage_outbound(origin_loss);
                            }
                            if let Some(NodeState::Pool(target)) =
                                node_states.get_mut(conn.target_id.as_str())
                            {
                                target.stage_inbound(accepted);
                            }
                        }
                        Some(NodeState::Source(_))
                        | Some(NodeState::EndCondition(_))
                        | Some(NodeState::Register(_))
                        | None => {}
                    }
                }
                Some(NodeState::Converter(_)) => {
                    let output_rate = match rate {
                        FlowRate::Fixed(rate) => u64::try_from(rate).unwrap_or(0),
                        FlowRate::All => 0,
                        _ => 0,
                    };
                    if let Some(NodeState::Converter(converter)) =
                        node_states.get_mut(conn.origin_id.as_str())
                    {
                        converter.stage_output_rate(output_rate);
                    }
                }
                Some(NodeState::Delay(_)) => {}
                // A validated diagram always has supported endpoints.
                // Missing/drain origins are reachable only on hand-constructed
                // unvalidated input and stage nothing.
                Some(NodeState::Drain(_))
                | Some(NodeState::EndCondition(_))
                | Some(NodeState::Register(_))
                | None => {}
            }
        }

        // Converter production is keyed by converter node, not output-connection
        // visitation. This preserves global flow-rate draw order while making
        // pull -> convert -> produce independent of origin-id sorting.
        let converter_ids: Vec<String> = node_states
            .iter()
            .filter_map(|(id, st)| match st {
                NodeState::Converter(_) => Some(id.clone()),
                _ => None,
            })
            .collect();
        for converter_id in converter_ids {
            let requested = match node_states.get_mut(converter_id.as_str()) {
                Some(NodeState::Converter(converter)) => converter.produce_and_commit(),
                _ => 0,
            };
            let Some(target_id) = converter_outputs.get(converter_id.as_str()) else {
                continue;
            };
            let accepted = requested.min(free_space(&node_states, &snapshot, target_id));
            if let Some(NodeState::Pool(target)) = node_states.get_mut(target_id.as_str()) {
                target.stage_inbound(accepted);
            }
        }

        // Delay release is keyed by delay node, like converter production. The
        // output connection label is a fixed hold duration, not a flow rate, so
        // it is not resolved during flow-order visitation and consumes no RNG.
        let delay_ids: Vec<String> = node_states
            .iter()
            .filter_map(|(id, st)| match st {
                NodeState::Delay(_) => Some(id.clone()),
                _ => None,
            })
            .collect();
        for delay_id in delay_ids {
            let Some(binding) = delay_outputs.get(delay_id.as_str()) else {
                continue;
            };
            let requested = match node_states.get_mut(delay_id.as_str()) {
                Some(NodeState::Delay(delay)) => delay.commit(binding.steps),
                _ => 0,
            };
            let accepted = requested.min(free_space(
                &node_states,
                &snapshot,
                binding.target_pool_id.as_str(),
            ));
            if let Some(NodeState::Pool(target)) =
                node_states.get_mut(binding.target_pool_id.as_str())
            {
                target.stage_inbound(accepted);
            }
        }

        let mut fired_passive_drains = BTreeSet::<String>::new();
        for binding in &trigger_bindings {
            let satisfied = trigger_origin_satisfied
                .get(binding.origin_pool_id.as_str())
                .copied()
                .unwrap_or(false);
            let should_fire = if binding.reverse {
                !satisfied
            } else {
                satisfied
            };
            if !should_fire || !fired_passive_drains.insert(binding.target_drain_id.clone()) {
                continue;
            }

            let drain_connection = diagram
                .connections
                .iter()
                .find(|conn| conn.id == binding.drain_input_connection_id)
                .expect("validated trigger binding references drain input resource connection");
            let available = snapshot
                .get(binding.drain_origin_pool_id.as_str())
                .copied()
                .unwrap_or(0);
            let rate = resource_flow_rate(drain_connection, &evolving_label_rates, &env, &mut rng)?;
            let requested = match rate {
                FlowRate::Fixed(rate) => u64::try_from(rate).unwrap_or(0).min(available),
                FlowRate::All => available,
                _ => 0,
            };
            if let Some(NodeState::Pool(origin)) =
                node_states.get_mut(binding.drain_origin_pool_id.as_str())
            {
                origin.stage_outbound(requested);
            }
        }

        // Commit staged deltas into pool state.
        for st in node_states.values_mut() {
            match st {
                NodeState::Pool(p) => p.commit(),
                NodeState::Source(_)
                | NodeState::Drain(_)
                | NodeState::Converter(_)
                | NodeState::Delay(_)
                | NodeState::Register(_)
                | NodeState::EndCondition(_) => {}
            }
        }

        let pool_deltas = pool_deltas_after_commit(&node_states, &snapshot);
        apply_post_commit_modifiers(
            &modifier_bindings,
            &pool_deltas,
            &mut node_states,
            &mut evolving_label_rates,
        )?;

        // Record each charted node after resource commit and post-commit modifiers.
        // End conditions are checked immediately after this and therefore observe
        // the same values recorded for the step.
        for id in &charted_ids {
            recorder.record(id, charted_value(&node_states, id));
        }

        for binding in &end_conditions {
            let value = charted_value(&node_states, binding.origin_node_id.as_str());
            if resolve_condition(binding.label.as_str(), value)? {
                end_condition_id = Some(binding.end_condition_id.clone());
                break;
            }
        }
        if end_condition_id.is_some() {
            break;
        }
    }

    Ok(recorder.finish(end_condition_id))
}

/// Play a deterministic Monte Carlo batch over a validated diagram.
///
/// This derives one quick-run seed per iteration from a SplitMix64 stream seeded
/// with `params.seed`, then delegates each row to [`run`]. The returned
/// [`BatchResult`] carries the ordered per-node matrix and population per-step
/// statistics.
///
/// Modifiers are well-defined in batches because each iteration is still an
/// ordinary quick run with fresh state. Node and label modifiers consume no PRNG
/// draws; they only react to per-iteration resource deltas. A modifier-only or
/// fixed-rate diagram therefore produces identical rows across iterations even
/// though `run_multiple` still derives a distinct seed for each row. Diagrams
/// containing `endCondition` nodes remain unsupported in M1 batches.
pub fn run_multiple(diagram: &Diagram, params: MultiRunParams) -> Result<BatchResult, EngineError> {
    if params.iterations == 0 {
        return Err(EngineError::Validation(vec![
            "run.iterations must be at least 1".to_string(),
        ]));
    }
    if diagram.nodes.iter().any(|node| node.is_end_condition()) {
        return Err(EngineError::Validation(vec![
            "run_multiple does not support endCondition nodes in M1".to_string(),
        ]));
    }

    let mut seed_gen = SeededRng::new(params.seed);
    let mut matrix: BTreeMap<String, Vec<Vec<i64>>> = BTreeMap::new();

    for _iteration in 0..params.iterations {
        let seed = seed_gen.next_u64();
        let row = run(
            diagram,
            RunParams {
                mode: "quick".to_string(),
                seed,
                steps: params.steps,
            },
        )?;

        for (node_id, series) in row.series() {
            matrix
                .entry(node_id.clone())
                .or_default()
                .push(series.clone());
        }
    }

    Ok(BatchResult::from_matrix(params.iterations, matrix))
}

#[derive(Debug, Clone)]
struct EndConditionBinding {
    end_condition_id: String,
    origin_node_id: String,
    label: String,
}

#[derive(Debug, Clone)]
struct ActivatorBinding {
    origin_node_id: String,
    label: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct RegisterBinding {
    register_id: String,
    formula: String,
    inputs: BTreeMap<char, String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct TriggerBinding {
    state_connection_id: String,
    origin_pool_id: String,
    origin_input_connection_id: String,
    target_drain_id: String,
    drain_origin_pool_id: String,
    drain_input_connection_id: String,
    reverse: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct DelayOutputBinding {
    target_pool_id: String,
    steps: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum ModifierTargetKind {
    Node,
    Label,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ModifierBinding {
    state_connection_id: String,
    origin_pool_id: String,
    target_kind: ModifierTargetKind,
    target_id: String,
    modifier: Modifier,
}

fn build_register_bindings(diagram: &Diagram) -> Vec<RegisterBinding> {
    let mut bindings = Vec::new();
    for node in &diagram.nodes {
        let crate::model::Node::Register(register) = node else {
            continue;
        };
        let inputs = diagram
            .connections
            .iter()
            .filter(|conn| conn.kind == ConnectionKind::State && conn.target_id == register.id)
            .filter_map(|conn| {
                crate::validate::register_input_letter(conn.label.as_str())
                    .map(|letter| (letter, conn.origin_id.clone()))
            })
            .collect::<BTreeMap<_, _>>();
        bindings.push(RegisterBinding {
            register_id: register.id.clone(),
            formula: register.formula.clone(),
            inputs,
        });
    }
    bindings.sort_by(|left, right| left.register_id.cmp(&right.register_id));
    bindings
}

fn evaluate_registers(
    bindings: &[RegisterBinding],
    pool_snapshot: &BTreeMap<String, u64>,
    node_states: &mut BTreeMap<String, NodeState>,
    default_die: Option<u32>,
) -> Result<BTreeMap<String, u64>, EngineError> {
    let mut values = BTreeMap::new();
    for binding in bindings {
        let letter_snapshot = binding
            .inputs
            .iter()
            .map(|(letter, pool_id)| {
                (
                    letter.to_string(),
                    pool_snapshot.get(pool_id.as_str()).copied().unwrap_or(0),
                )
            })
            .collect::<BTreeMap<_, _>>();
        let env = SnapshotEnv::new(&letter_snapshot, default_die);
        let value = resolve_formula(binding.formula.as_str(), &env)?;
        if let Some(NodeState::Register(register)) =
            node_states.get_mut(binding.register_id.as_str())
        {
            register.set_value(value);
        }
        values.insert(binding.register_id.clone(), value);
    }
    Ok(values)
}

fn pool_snapshot(states: &BTreeMap<String, NodeState>) -> BTreeMap<String, u64> {
    states
        .iter()
        .filter_map(|(id, st)| match st {
            NodeState::Pool(p) => Some((id.clone(), p.value())),
            _ => None,
        })
        .collect()
}

fn build_modifier_bindings(
    diagram: &Diagram,
) -> Result<(Vec<ModifierBinding>, BTreeMap<String, i64>), EngineError> {
    let mut bindings = Vec::new();
    let mut label_rates = BTreeMap::new();

    for conn in diagram
        .connections
        .iter()
        .filter(|conn| conn.kind == ConnectionKind::State)
    {
        let target_is_pool = diagram
            .nodes
            .iter()
            .any(|node| node.id() == conn.target_id && node.is_pool());
        let target_resource = diagram
            .connections
            .iter()
            .find(|target| target.kind == ConnectionKind::Resource && target.id == conn.target_id);
        let Some(target_kind) = target_is_pool
            .then_some(ModifierTargetKind::Node)
            .or_else(|| target_resource.map(|_| ModifierTargetKind::Label))
        else {
            continue;
        };

        let modifier = resolve_modifier(conn.label.as_str())?;
        if target_kind == ModifierTargetKind::Label {
            if modifier.denominator != 1 {
                return Err(EngineError::Validation(vec![format!(
                    "connection {}: label modifier {:?} must be an integer modifier",
                    conn.id, conn.label
                )]));
            }
            let target_resource = target_resource.expect("label modifier has resource target");
            label_rates.insert(
                target_resource.id.clone(),
                parse_canonical_fixed_rate(target_resource.label.as_str())?,
            );
        }

        bindings.push(ModifierBinding {
            state_connection_id: conn.id.clone(),
            origin_pool_id: conn.origin_id.clone(),
            target_kind,
            target_id: conn.target_id.clone(),
            modifier,
        });
    }

    bindings.sort_by(|left, right| {
        left.state_connection_id
            .as_bytes()
            .cmp(right.state_connection_id.as_bytes())
    });
    Ok((bindings, label_rates))
}

fn build_trigger_bindings(diagram: &Diagram) -> Result<Vec<TriggerBinding>, EngineError> {
    let mut bindings = Vec::new();
    for conn in diagram
        .connections
        .iter()
        .filter(|conn| conn.kind == ConnectionKind::State)
    {
        let trigger = match resolve_trigger(conn.label.as_str()) {
            Ok(trigger) => trigger,
            Err(EngineError::Trigger(_)) => continue,
            Err(_) => unreachable!("resolve_trigger only returns Trigger errors"),
        };
        let Some(target_drain) = diagram
            .nodes
            .iter()
            .find(|node| node.id() == conn.target_id && node.is_passive_drain())
        else {
            continue;
        };
        let origin_input = diagram
            .connections
            .iter()
            .find(|candidate| {
                candidate.kind == ConnectionKind::Resource
                    && candidate.target_id == conn.origin_id
                    && endpoint_pair_is_pool_to_pool(diagram, candidate)
            })
            .expect("validated trigger origin has one inbound pool-to-pool resource connection");
        let drain_input = diagram
            .connections
            .iter()
            .find(|candidate| {
                candidate.kind == ConnectionKind::Resource
                    && candidate.target_id == target_drain.id()
                    && endpoint_pair_is_pool_to_drain(diagram, candidate)
            })
            .expect("validated passive drain has one inbound pool-to-drain resource connection");
        bindings.push(TriggerBinding {
            state_connection_id: conn.id.clone(),
            origin_pool_id: conn.origin_id.clone(),
            origin_input_connection_id: origin_input.id.clone(),
            target_drain_id: conn.target_id.clone(),
            drain_origin_pool_id: drain_input.origin_id.clone(),
            drain_input_connection_id: drain_input.id.clone(),
            reverse: trigger == TriggerKind::Reverse,
        });
    }

    bindings.sort_by(|left, right| {
        left.state_connection_id
            .as_bytes()
            .cmp(right.state_connection_id.as_bytes())
    });
    Ok(bindings)
}

fn build_delay_outputs(
    diagram: &Diagram,
    node_states: &BTreeMap<String, NodeState>,
) -> Result<BTreeMap<String, DelayOutputBinding>, EngineError> {
    let mut outputs = BTreeMap::new();
    for conn in diagram
        .connections
        .iter()
        .filter(|conn| conn.kind == ConnectionKind::Resource)
    {
        if !matches!(
            node_states.get(conn.origin_id.as_str()),
            Some(NodeState::Delay(_))
        ) {
            continue;
        }
        let steps = parse_canonical_fixed_rate(conn.label.as_str())?;
        if steps <= 0 {
            return Err(EngineError::Validation(vec![format!(
                "connection {}: delay output steps must be positive",
                conn.id
            )]));
        }
        outputs.insert(
            conn.origin_id.clone(),
            DelayOutputBinding {
                target_pool_id: conn.target_id.clone(),
                steps: u64::try_from(steps).unwrap_or(u64::MAX),
            },
        );
    }
    Ok(outputs)
}

fn endpoint_pair_is_pool_to_pool(diagram: &Diagram, connection: &crate::model::Connection) -> bool {
    let origin = diagram
        .nodes
        .iter()
        .find(|node| node.id() == connection.origin_id);
    let target = diagram
        .nodes
        .iter()
        .find(|node| node.id() == connection.target_id);
    matches!((origin, target), (Some(origin), Some(target)) if origin.is_pool() && target.is_pool())
}

fn endpoint_pair_is_pool_to_drain(
    diagram: &Diagram,
    connection: &crate::model::Connection,
) -> bool {
    let origin = diagram
        .nodes
        .iter()
        .find(|node| node.id() == connection.origin_id);
    let target = diagram
        .nodes
        .iter()
        .find(|node| node.id() == connection.target_id);
    matches!((origin, target), (Some(origin), Some(target)) if origin.is_pool() && target.is_drain())
}

fn parse_canonical_fixed_rate(label: &str) -> Result<i64, EngineError> {
    if label == "0" || nonzero_decimal_without_leading_zero(label) {
        label.parse::<i64>().map_err(|err| {
            EngineError::Validation(vec![format!(
                "fixed resource label {label:?} cannot initialize a modifier rate: {err}"
            )])
        })
    } else {
        Err(EngineError::Validation(vec![format!(
            "fixed resource label {label:?} cannot initialize a modifier rate"
        )]))
    }
}

fn nonzero_decimal_without_leading_zero(value: &str) -> bool {
    let mut chars = value.chars();
    matches!(chars.next(), Some('1'..='9')) && chars.all(|c| c.is_ascii_digit())
}

fn pool_deltas_after_commit(
    states: &BTreeMap<String, NodeState>,
    snapshot: &BTreeMap<String, u64>,
) -> BTreeMap<String, i64> {
    states
        .iter()
        .filter_map(|(id, state)| match state {
            NodeState::Pool(pool) => Some((
                id.clone(),
                saturating_signed_delta(
                    pool.value(),
                    snapshot.get(id.as_str()).copied().unwrap_or(0),
                ),
            )),
            NodeState::Source(_)
            | NodeState::Drain(_)
            | NodeState::Converter(_)
            | NodeState::Delay(_)
            | NodeState::Register(_)
            | NodeState::EndCondition(_) => None,
        })
        .collect()
}

fn saturating_signed_delta(after: u64, before: u64) -> i64 {
    let delta = i128::from(after) - i128::from(before);
    delta.clamp(i128::from(i64::MIN), i128::from(i64::MAX)) as i64
}

fn apply_post_commit_modifiers(
    modifier_bindings: &[ModifierBinding],
    pool_deltas: &BTreeMap<String, i64>,
    node_states: &mut BTreeMap<String, NodeState>,
    evolving_label_rates: &mut BTreeMap<String, i64>,
) -> Result<(), EngineError> {
    let mut node_deltas = BTreeMap::<String, i64>::new();
    let mut label_deltas = BTreeMap::<String, i64>::new();

    for binding in modifier_bindings {
        let delta_s = pool_deltas
            .get(binding.origin_pool_id.as_str())
            .copied()
            .unwrap_or(0);
        let delta = apply_modifier(binding.modifier, delta_s)?;
        match binding.target_kind {
            ModifierTargetKind::Node => {
                checked_add_modifier_delta(&mut node_deltas, binding.target_id.as_str(), delta)?
            }
            ModifierTargetKind::Label => {
                checked_add_modifier_delta(&mut label_deltas, binding.target_id.as_str(), delta)?
            }
        }
    }

    for (target_id, delta) in node_deltas {
        if let Some(NodeState::Pool(pool)) = node_states.get_mut(target_id.as_str()) {
            pool.apply_modifier_delta(delta);
        }
    }
    for (target_id, delta) in label_deltas {
        let rate = evolving_label_rates.entry(target_id.clone()).or_default();
        *rate = rate.checked_add(delta).ok_or_else(|| {
            EngineError::ModifierApplication(format!(
                "label modifier rate for connection {target_id:?} overflows i64"
            ))
        })?;
    }

    Ok(())
}

fn checked_add_modifier_delta(
    deltas: &mut BTreeMap<String, i64>,
    target_id: &str,
    delta: i64,
) -> Result<(), EngineError> {
    let accumulated = deltas.entry(target_id.to_string()).or_default();
    *accumulated = accumulated.checked_add(delta).ok_or_else(|| {
        EngineError::ModifierApplication(format!(
            "modifier delta for target {target_id:?} overflows i64"
        ))
    })?;
    Ok(())
}

fn resource_flow_rate(
    conn: &crate::model::Connection,
    evolving_label_rates: &BTreeMap<String, i64>,
    env: &SnapshotEnv<'_>,
    rng: &mut impl Rng,
) -> Result<FlowRate, EngineError> {
    match evolving_label_rates.get(conn.id.as_str()) {
        Some(rate) => Ok(FlowRate::Fixed((*rate).max(0))),
        None => resolve_flow_rate(conn.label.as_str(), env, rng),
    }
}

fn activators_by_target(
    diagram: &Diagram,
    states: &BTreeMap<String, NodeState>,
) -> BTreeMap<String, Vec<ActivatorBinding>> {
    let mut activators = BTreeMap::<String, Vec<ActivatorBinding>>::new();
    for conn in &diagram.connections {
        if conn.kind != ConnectionKind::State {
            continue;
        }
        if resolve_trigger(conn.label.as_str()).is_ok() {
            continue;
        }
        if crate::validate::register_input_letter(conn.label.as_str()).is_some() {
            continue;
        }
        if !matches!(
            states.get(conn.origin_id.as_str()),
            Some(NodeState::Pool(_)) | Some(NodeState::Register(_))
        ) {
            continue;
        }
        if !matches!(
            states.get(conn.target_id.as_str()),
            Some(NodeState::Source(_)) | Some(NodeState::Drain(_))
        ) {
            continue;
        }
        activators
            .entry(conn.target_id.clone())
            .or_default()
            .push(ActivatorBinding {
                origin_node_id: conn.origin_id.clone(),
                label: conn.label.clone(),
            });
    }
    activators
}

fn inhibited_nodes(
    activators: &BTreeMap<String, Vec<ActivatorBinding>>,
    snapshot: &BTreeMap<String, u64>,
) -> Result<BTreeSet<String>, EngineError> {
    let mut inhibited = BTreeSet::new();
    for (target_id, bindings) in activators {
        let mut all_true = true;
        for binding in bindings {
            let value = snapshot
                .get(binding.origin_node_id.as_str())
                .copied()
                .unwrap_or(0);
            if !resolve_condition(binding.label.as_str(), value)? {
                all_true = false;
            }
        }
        if !all_true {
            inhibited.insert(target_id.clone());
        }
    }
    Ok(inhibited)
}

fn resource_connection_is_inhibited(
    conn: &crate::model::Connection,
    states: &BTreeMap<String, NodeState>,
    inhibited: &BTreeSet<String>,
) -> bool {
    if matches!(
        states.get(conn.origin_id.as_str()),
        Some(NodeState::Source(_))
    ) && inhibited.contains(conn.origin_id.as_str())
    {
        return true;
    }
    matches!(
        states.get(conn.target_id.as_str()),
        Some(NodeState::Drain(_))
    ) && inhibited.contains(conn.target_id.as_str())
}

fn free_space(
    states: &BTreeMap<String, NodeState>,
    snapshot: &BTreeMap<String, u64>,
    pool_id: &str,
) -> u64 {
    match states.get(pool_id) {
        Some(NodeState::Pool(pool)) => free_space_for_pool(pool, snapshot, pool_id),
        _ => 0,
    }
}

fn free_space_for_pool(
    pool: &crate::nodes::PoolState,
    snapshot: &BTreeMap<String, u64>,
    pool_id: &str,
) -> u64 {
    match pool.capacity() {
        Some(capacity) => capacity.saturating_sub(snapshot.get(pool_id).copied().unwrap_or(0)),
        None => u64::MAX,
    }
}

/// The current value of a charted node. Charted nodes are always pools in M1
/// or passive registers; `0` is a safe non-panicking default for uncharted node
/// kinds on hand-constructed diagrams.
fn charted_value(states: &BTreeMap<String, NodeState>, id: &str) -> u64 {
    match states.get(id) {
        Some(NodeState::Pool(p)) => p.value(),
        Some(NodeState::Register(r)) => r.value(),
        Some(NodeState::Delay(d)) => d.in_process(),
        _ => {
            debug_assert!(
                false,
                "charted node {id:?} is not a pool/register; validated diagrams cannot reach this"
            );
            0
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::load;
    use crate::model::{Node, PoolNode, Resources};

    /// Regression for the duplicate-node-id case: even if a malformed diagram
    /// carries two charted nodes sharing an id, `run` must record that id exactly
    /// once per step, so the series length stays `steps + 1`. `load` now rejects
    /// duplicate ids, so this is built directly (not via `load`) to exercise
    /// `run`'s defense-in-depth on a hand-constructed diagram.
    #[test]
    fn duplicate_charted_ids_do_not_inflate_series_length() {
        let diagram = Diagram {
            version: 1,
            id: None,
            name: None,
            default_die: None,
            nodes: vec![
                Node::Pool(PoolNode {
                    id: "p".to_string(),
                    label: None,
                    show_in_chart: true,
                    resources: Resources { default: 0 },
                    capacity: None,
                    overflow_action: None,
                }),
                Node::Pool(PoolNode {
                    id: "p".to_string(),
                    label: None,
                    show_in_chart: true,
                    resources: Resources { default: 5 },
                    capacity: None,
                    overflow_action: None,
                }),
            ],
            connections: vec![],
        };

        let result = run(
            &diagram,
            RunParams {
                mode: "quick".to_string(),
                seed: 0,
                steps: 3,
            },
        )
        .unwrap();

        assert_eq!(
            result.series().len(),
            1,
            "the duplicate id collapses to one key"
        );
        assert_eq!(
            result.series()["p"].len(),
            4,
            "series length must be steps+1, not a multiple of it"
        );
    }

    fn params(steps: u64) -> RunParams {
        RunParams {
            mode: "quick".to_string(),
            seed: 0,
            steps,
        }
    }

    #[test]
    fn modifier_bindings_ignore_activators_parse_labels_and_sort_by_state_connection_id() {
        let diagram = load(
            r#"{
              "version": 1,
              "nodes": [
                { "id": "src", "type": "source", "activationMode": "automatic" },
                { "id": "ctrl", "type": "pool", "resources": { "default": 0 } },
                { "id": "a", "type": "pool", "resources": { "default": 0 } },
                { "id": "b", "type": "pool", "resources": { "default": 0 } }
              ],
              "connections": [
                { "id": "feed_a", "kind": "resource", "originId": "src", "targetId": "a", "label": "1" },
                { "id": "feed_b", "kind": "resource", "originId": "src", "targetId": "b", "label": "2" },
                { "id": "z_node_mod", "kind": "state", "originId": "a", "targetId": "b", "label": "-1/2" },
                { "id": "a_label_mod", "kind": "state", "originId": "ctrl", "targetId": "feed_a", "label": "+3" },
                { "id": "gate_src", "kind": "state", "originId": "ctrl", "targetId": "src", "label": ">=1" }
              ]
            }"#,
        )
        .unwrap();

        let (bindings, label_rates) = build_modifier_bindings(&diagram).unwrap();

        assert_eq!(
            bindings
                .iter()
                .map(|binding| binding.state_connection_id.as_str())
                .collect::<Vec<_>>(),
            vec!["a_label_mod", "z_node_mod"]
        );
        assert_eq!(bindings[0].target_kind, ModifierTargetKind::Label);
        assert_eq!(bindings[0].origin_pool_id, "ctrl");
        assert_eq!(bindings[0].target_id, "feed_a");
        assert_eq!(bindings[0].modifier.numerator, 3);
        assert_eq!(bindings[0].modifier.denominator, 1);
        assert_eq!(bindings[1].target_kind, ModifierTargetKind::Node);
        assert_eq!(bindings[1].origin_pool_id, "a");
        assert_eq!(bindings[1].target_id, "b");
        assert_eq!(bindings[1].modifier.numerator, -1);
        assert_eq!(bindings[1].modifier.denominator, 2);
        assert_eq!(label_rates.get("feed_a"), Some(&1));
        assert!(!label_rates.contains_key("feed_b"));
    }

    #[test]
    fn modifier_label_rates_initialize_from_canonical_fixed_labels_syntactically() {
        let diagram = load(
            r#"{
              "version": 1,
              "nodes": [
                { "id": "src", "type": "source", "activationMode": "automatic" },
                { "id": "a", "type": "pool", "resources": { "default": 0 } },
                { "id": "b", "type": "pool", "resources": { "default": 0 } }
              ],
              "connections": [
                { "id": "zero", "kind": "resource", "originId": "src", "targetId": "a", "label": "0" },
                { "id": "fixed", "kind": "resource", "originId": "src", "targetId": "b", "label": "12" },
                { "id": "mod_fixed", "kind": "state", "originId": "a", "targetId": "fixed", "label": "-2" },
                { "id": "mod_zero", "kind": "state", "originId": "b", "targetId": "zero", "label": "+1" }
              ]
            }"#,
        )
        .unwrap();

        let (_bindings, label_rates) = build_modifier_bindings(&diagram).unwrap();

        assert_eq!(label_rates.get("fixed"), Some(&12));
        assert_eq!(label_rates.get("zero"), Some(&0));
    }

    #[test]
    fn modifier_bindings_reject_fractional_label_modifiers() {
        let mut diagram = load(
            r#"{
              "version": 1,
              "nodes": [
                { "id": "src", "type": "source", "activationMode": "automatic" },
                { "id": "pool", "type": "pool", "resources": { "default": 0 } }
              ],
              "connections": [
                { "id": "feed", "kind": "resource", "originId": "src", "targetId": "pool", "label": "1" }
              ]
            }"#,
        )
        .unwrap();
        diagram.connections.push(crate::model::Connection {
            id: "bad".to_string(),
            kind: ConnectionKind::State,
            origin_id: "pool".to_string(),
            target_id: "feed".to_string(),
            label: "+1/2".to_string(),
        });

        match build_modifier_bindings(&diagram) {
            Err(EngineError::Validation(v)) => assert!(
                v.iter().any(|m| m.contains("integer modifier")),
                "got: {v:?}"
            ),
            other => panic!("expected Validation, got: {other:?}"),
        }
    }

    #[test]
    fn modifier_bindings_reject_noncanonical_label_rate_without_flow_resolution() {
        let mut diagram = load(
            r#"{
              "version": 1,
              "defaultDie": 6,
              "nodes": [
                { "id": "src", "type": "source", "activationMode": "automatic" },
                { "id": "pool", "type": "pool", "resources": { "default": 0 } }
              ],
              "connections": [
                { "id": "dice", "kind": "resource", "originId": "src", "targetId": "pool", "label": "D" }
              ]
            }"#,
        )
        .unwrap();
        diagram.connections.push(crate::model::Connection {
            id: "mod_dice".to_string(),
            kind: ConnectionKind::State,
            origin_id: "pool".to_string(),
            target_id: "dice".to_string(),
            label: "+1".to_string(),
        });

        match build_modifier_bindings(&diagram) {
            Err(EngineError::Validation(v)) => assert!(
                v.iter().any(|m| m.contains("cannot initialize")),
                "got: {v:?}"
            ),
            other => panic!("expected Validation, got: {other:?}"),
        }
    }

    #[test]
    fn modifier_bindings_reject_handbuilt_noncanonical_fixed_labels() {
        let mut leading_zero = load(
            r#"{
              "version": 1,
              "nodes": [
                { "id": "src", "type": "source", "activationMode": "automatic" },
                { "id": "pool", "type": "pool", "resources": { "default": 0 } }
              ],
              "connections": []
            }"#,
        )
        .unwrap();
        leading_zero.connections.push(crate::model::Connection {
            id: "target".to_string(),
            kind: ConnectionKind::Resource,
            origin_id: "src".to_string(),
            target_id: "pool".to_string(),
            label: "01".to_string(),
        });
        leading_zero.connections.push(crate::model::Connection {
            id: "mod_target".to_string(),
            kind: ConnectionKind::State,
            origin_id: "pool".to_string(),
            target_id: "target".to_string(),
            label: "+1".to_string(),
        });
        match build_modifier_bindings(&leading_zero) {
            Err(EngineError::Validation(v)) => assert!(
                v.iter().any(|m| m.contains("cannot initialize")),
                "got: {v:?}"
            ),
            other => panic!("expected Validation, got: {other:?}"),
        }

        let mut negative = leading_zero.clone();
        negative.connections[0].label = "-1".to_string();
        match build_modifier_bindings(&negative) {
            Err(EngineError::Validation(v)) => assert!(
                v.iter().any(|m| m.contains("cannot initialize")),
                "got: {v:?}"
            ),
            other => panic!("expected Validation, got: {other:?}"),
        }
    }

    #[test]
    fn targeted_resource_rate_uses_evolving_rate_without_resolving_label() {
        let conn = crate::model::Connection {
            id: "target".to_string(),
            kind: ConnectionKind::Resource,
            origin_id: "src".to_string(),
            target_id: "pool".to_string(),
            label: "D".to_string(),
        };
        let snapshot = BTreeMap::new();
        let env = SnapshotEnv::new(&snapshot, None);
        let mut rng = SeededRng::new(0);
        let mut rates = BTreeMap::new();
        rates.insert("target".to_string(), 7);

        match resource_flow_rate(&conn, &rates, &env, &mut rng).unwrap() {
            FlowRate::Fixed(rate) => assert_eq!(rate, 7),
            other => panic!("expected fixed evolving rate, got: {other:?}"),
        }

        rates.insert("target".to_string(), -3);
        match resource_flow_rate(&conn, &rates, &env, &mut rng).unwrap() {
            FlowRate::Fixed(rate) => assert_eq!(rate, 0),
            other => panic!("expected clamped fixed evolving rate, got: {other:?}"),
        }
    }

    #[test]
    fn non_targeted_resource_rate_uses_existing_flow_resolution() {
        let conn = crate::model::Connection {
            id: "dice".to_string(),
            kind: ConnectionKind::Resource,
            origin_id: "src".to_string(),
            target_id: "pool".to_string(),
            label: "D".to_string(),
        };
        let snapshot = BTreeMap::new();
        let env_without_default = SnapshotEnv::new(&snapshot, None);
        let mut rng = SeededRng::new(0);
        let rates = BTreeMap::new();
        let err = resource_flow_rate(&conn, &rates, &env_without_default, &mut rng).unwrap_err();
        assert!(matches!(err, EngineError::Flow(_)), "got: {err:?}");

        let env_with_default = SnapshotEnv::new(&snapshot, Some(6));
        match resource_flow_rate(&conn, &rates, &env_with_default, &mut rng).unwrap() {
            FlowRate::Fixed(rate) => assert_eq!(rate, 2),
            other => panic!("expected resolved dice fixed rate, got: {other:?}"),
        }
    }

    #[test]
    fn pool_to_pool_transfer_stalls_when_origin_is_empty() {
        let diagram = load(
            r#"{
              "version": 1,
              "nodes": [
                { "id": "a", "type": "pool", "showInChart": true, "resources": { "default": 2 } },
                { "id": "b", "type": "pool", "showInChart": true, "resources": { "default": 0 } }
              ],
              "connections": [
                { "id": "pull", "kind": "resource", "originId": "a", "targetId": "b", "label": "1" }
              ]
            }"#,
        )
        .unwrap();

        let result = run(&diagram, params(3)).unwrap();
        assert_eq!(result.series()["a"], vec![2, 1, 0, 0]);
        assert_eq!(result.series()["b"], vec![0, 1, 2, 2]);
    }

    #[test]
    fn source_push_is_clamped_to_target_capacity() {
        let diagram = load(
            r#"{
              "version": 1,
              "nodes": [
                { "id": "src", "type": "source", "activationMode": "automatic" },
                { "id": "pool", "type": "pool", "showInChart": true, "resources": { "default": 0 }, "capacity": 3 }
              ],
              "connections": [
                { "id": "fill", "kind": "resource", "originId": "src", "targetId": "pool", "label": "2" }
              ]
            }"#,
        )
        .unwrap();

        let result = run(&diagram, params(3)).unwrap();
        assert_eq!(result.series()["pool"], vec![0, 2, 3, 3]);
    }

    #[test]
    fn block_and_drain_overflow_differ_only_in_origin_loss() {
        let block = load(
            r#"{
              "version": 1,
              "nodes": [
                { "id": "a", "type": "pool", "showInChart": true, "resources": { "default": 5 } },
                { "id": "b", "type": "pool", "showInChart": true, "resources": { "default": 0 }, "capacity": 3, "overflowAction": "block" }
              ],
              "connections": [
                { "id": "pull", "kind": "resource", "originId": "a", "targetId": "b", "label": "5" }
              ]
            }"#,
        )
        .unwrap();
        let drain = load(
            r#"{
              "version": 1,
              "nodes": [
                { "id": "a", "type": "pool", "showInChart": true, "resources": { "default": 5 } },
                { "id": "b", "type": "pool", "showInChart": true, "resources": { "default": 0 }, "capacity": 3, "overflowAction": "drain" }
              ],
              "connections": [
                { "id": "pull", "kind": "resource", "originId": "a", "targetId": "b", "label": "5" }
              ]
            }"#,
        )
        .unwrap();

        let block_result = run(&block, params(1)).unwrap();
        let drain_result = run(&drain, params(1)).unwrap();
        assert_eq!(block_result.series()["a"], vec![5, 2]);
        assert_eq!(drain_result.series()["a"], vec![5, 0]);
        assert_eq!(block_result.series()["b"], vec![0, 3]);
        assert_eq!(drain_result.series()["b"], vec![0, 3]);
    }
}
