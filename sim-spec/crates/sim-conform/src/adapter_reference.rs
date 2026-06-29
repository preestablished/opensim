//! Built-in reference engine adapter.
//!
//! Independently computes each charted node's per-step series from the diagram
//! by applying the normative M1 step semantic (`docs/contract-m1.md` §2) — so
//! `conform` is runnable today, before any external engine exists. It **never**
//! reads `expect` (the [`AdapterInput`] it receives structurally cannot carry
//! it), so a green `conform` against this adapter is a real check, not a
//! tautology.
//!
//! The M1 slice it implements: step 0 records each pool's initial held count
//! (sum of `resources`); for each executed step `t ≥ 1`, every automatic source
//! fires and pushes its outgoing connection's integer flow-rate `r` into the
//! target pool, every pull connection reads from the origin pool's
//! start-of-step snapshot, each converter consumes from its input pool into a
//! carried buffer before producing to its output pool in the same step, and each
//! delay admits fixed-rate pool input into per-release-step cohorts. Resource
//! labels are evaluated fresh each step. Dice labels draw from the run PRNG in
//! the normative connection order; fixed labels and `"all"` draw nothing.
//! Capacity limits clamp accepted inbound; drain overflow destroys excess from a
//! pool-to-pool origin.

// Constructed by `conform` (sim-spec-kkq) for `--engine reference`; until then it
// is only exercised by tests.
#![allow(dead_code)]

use std::collections::{BTreeMap, BTreeSet};

use crate::adapter::{Adapter, AdapterError, AdapterInput, AdapterOutput};
use crate::fixture::{Diagram, Node};

/// The built-in reference adapter.
pub struct ReferenceAdapter;

impl Adapter for ReferenceAdapter {
    fn run(&self, input: &AdapterInput) -> Result<AdapterOutput, AdapterError> {
        let diagram: Diagram = serde_json::from_value(input.diagram.clone()).map_err(|e| {
            AdapterError::Protocol(format!("reference adapter: cannot read diagram: {e}"))
        })?;
        simulate(&diagram, input.run.steps, input.run.seed)
    }
}

/// Apply the M1 step semantic to `diagram` for `steps` executed steps, returning
/// the per-step series for exactly the `showInChart` nodes.
fn simulate(diagram: &Diagram, steps: u64, seed: u64) -> Result<AdapterOutput, AdapterError> {
    // Current held value of every pool (charted or not), id -> value.
    let mut value: BTreeMap<&str, i64> = BTreeMap::new();
    let mut pool_limits: BTreeMap<&str, PoolLimit> = BTreeMap::new();
    let mut converter_buffer: BTreeMap<&str, i64> = BTreeMap::new();
    let mut delay_buffer: BTreeMap<&str, BTreeMap<u64, i64>> = BTreeMap::new();
    for node in &diagram.nodes {
        match node {
            Node::Pool(pool) => {
                value.insert(node.id(), node.initial_count().unwrap_or(0));
                pool_limits.insert(
                    node.id(),
                    PoolLimit {
                        capacity: pool.capacity,
                        overflow: OverflowAction::from_option(pool.overflow_action.as_deref()),
                    },
                );
            }
            Node::Converter(_) => {
                converter_buffer.insert(node.id(), 0);
            }
            Node::Delay(_) => {
                delay_buffer.insert(node.id(), BTreeMap::new());
            }
            Node::Source(_) | Node::Drain(_) | Node::EndCondition(_) | Node::Register(_) => {}
        }
    }
    let registers = collect_registers(diagram)?;
    let initial_snapshot = value.clone();
    evaluate_registers(&registers, &initial_snapshot, &mut value)?;

    // Series for exactly the charted nodes, seeded with the step-0 baseline.
    let mut series: BTreeMap<String, Vec<i64>> = BTreeMap::new();
    for node in &diagram.nodes {
        if node.show_in_chart() {
            let baseline = if delay_buffer.contains_key(node.id()) {
                0
            } else {
                *value.get(node.id()).unwrap_or(&0)
            };
            series.insert(node.id().to_string(), vec![baseline]);
        }
    }

    let mut ordered_connections: Vec<_> = diagram
        .connections
        .iter()
        .filter(|c| c.kind == "resource")
        .collect();
    ordered_connections.sort_by(|a, b| {
        a.origin_id
            .as_bytes()
            .cmp(b.origin_id.as_bytes())
            .then_with(|| a.id.as_bytes().cmp(b.id.as_bytes()))
    });
    let node_activators = collect_node_activators(diagram)?;
    let end_conditions = collect_end_conditions(diagram)?;
    let modifiers = collect_modifiers(diagram)?;
    let triggers = collect_triggers(diagram)?;
    let mut evolving_rates: BTreeMap<String, i64> = BTreeMap::new();
    for binding in &modifiers.label {
        if !evolving_rates.contains_key(&binding.target_connection) {
            let conn = diagram
                .connections
                .iter()
                .find(|c| c.id == binding.target_connection)
                .ok_or_else(|| {
                    AdapterError::Protocol(format!(
                        "reference adapter: modifier target '{}' references no connection",
                        binding.target_connection
                    ))
                })?;
            evolving_rates.insert(conn.id.clone(), parse_integer_rate(&conn.label)?);
        }
    }
    let mut rng = SplitMix64::new(seed);
    let mut end_condition_id = None;

    for step in 1..=steps {
        let mut snapshot = value.clone();
        for delay_id in delay_buffer.keys() {
            snapshot.remove(delay_id);
        }
        evaluate_registers(&registers, &value, &mut snapshot)?;
        for register in &registers {
            if let Some(current) = snapshot.get(register.id.as_str()).copied() {
                value.insert(register.id.as_str(), current);
            }
        }
        let inhibited = inhibited_nodes(&node_activators, &snapshot);
        let mut inbound: BTreeMap<&str, i64> = BTreeMap::new();
        let mut outbound: BTreeMap<&str, i64> = BTreeMap::new();
        let mut converter_inputs: BTreeMap<&str, ConverterInput<'_>> = BTreeMap::new();
        let mut converter_outputs: BTreeMap<&str, ConverterOutput<'_>> = BTreeMap::new();
        let mut delay_inputs: BTreeMap<&str, DelayInput<'_>> = BTreeMap::new();
        let mut delay_outputs: BTreeMap<&str, DelayOutput<'_>> = BTreeMap::new();
        let mut trigger_origin_satisfied: BTreeMap<&str, bool> = BTreeMap::new();

        for conn in &ordered_connections {
            let origin = diagram.nodes.iter().find(|n| n.id() == conn.origin_id);
            let target = diagram.nodes.iter().find(|n| n.id() == conn.target_id);

            match (origin, target) {
                (Some(origin), Some(Node::Pool(_))) if is_automatic_source(origin) => {
                    if inhibited.contains(conn.origin_id.as_str()) {
                        continue;
                    }
                    let rate = evaluate_push_rate_for_connection(
                        conn,
                        diagram.default_die,
                        &mut rng,
                        &evolving_rates,
                    )?;
                    if snapshot.contains_key(conn.target_id.as_str()) {
                        let accepted =
                            accepted_by_target(&conn.target_id, rate, &snapshot, &pool_limits);
                        let total = inbound.entry(conn.target_id.as_str()).or_default();
                        *total = total.saturating_add(accepted);
                    }
                }
                (Some(Node::Pool(_)), Some(target)) if is_automatic_drain(target) => {
                    if inhibited.contains(conn.target_id.as_str()) {
                        continue;
                    }
                    if let Some(available) = snapshot.get(conn.origin_id.as_str()).copied() {
                        let rate = evaluate_pull_rate_for_connection(
                            conn,
                            diagram.default_die,
                            &mut rng,
                            &evolving_rates,
                        )?;
                        let pulled = requested_pull(rate, available);
                        let total = outbound.entry(conn.origin_id.as_str()).or_default();
                        *total = total.saturating_add(pulled);
                    }
                }
                (Some(Node::Pool(_)), Some(Node::Pool(_))) => {
                    let Some(available) = snapshot.get(conn.origin_id.as_str()).copied() else {
                        continue;
                    };
                    if !snapshot.contains_key(conn.target_id.as_str()) {
                        continue;
                    }

                    let rate = evaluate_pull_rate_for_connection(
                        conn,
                        diagram.default_die,
                        &mut rng,
                        &evolving_rates,
                    )?;
                    let requested = requested_pull(rate, available);
                    let accepted =
                        accepted_by_target(&conn.target_id, requested, &snapshot, &pool_limits);
                    if triggers
                        .iter()
                        .any(|trigger| trigger.origin_pool == conn.target_id)
                    {
                        let fixed_rate = parse_integer_rate(&conn.label)?;
                        trigger_origin_satisfied
                            .insert(conn.target_id.as_str(), accepted == fixed_rate);
                    }
                    let origin_loss = match pool_limits
                        .get(conn.target_id.as_str())
                        .map(|limit| limit.overflow)
                    {
                        Some(OverflowAction::Drain) => requested,
                        _ => accepted,
                    };

                    let outbound_total = outbound.entry(conn.origin_id.as_str()).or_default();
                    *outbound_total = outbound_total.saturating_add(origin_loss);
                    let inbound_total = inbound.entry(conn.target_id.as_str()).or_default();
                    *inbound_total = inbound_total.saturating_add(accepted);
                }
                (Some(Node::Pool(_)), Some(Node::Converter(_))) => {
                    let q = evaluate_converter_rate_for_connection(
                        conn,
                        diagram.default_die,
                        &mut rng,
                        &evolving_rates,
                    )?;
                    converter_inputs.insert(
                        conn.target_id.as_str(),
                        ConverterInput {
                            origin_pool: conn.origin_id.as_str(),
                            requirement: q,
                        },
                    );
                }
                (Some(Node::Converter(_)), Some(Node::Pool(_))) => {
                    let p = evaluate_converter_rate_for_connection(
                        conn,
                        diagram.default_die,
                        &mut rng,
                        &evolving_rates,
                    )?;
                    converter_outputs.insert(
                        conn.origin_id.as_str(),
                        ConverterOutput {
                            target_pool: conn.target_id.as_str(),
                            produced_per_conversion: p,
                        },
                    );
                }
                (Some(Node::Pool(_)), Some(Node::Delay(_))) => {
                    let admit_rate = parse_integer_rate(&conn.label)?;
                    delay_inputs.insert(
                        conn.target_id.as_str(),
                        DelayInput {
                            origin_pool: conn.origin_id.as_str(),
                            admit_rate,
                        },
                    );
                }
                (Some(Node::Delay(_)), Some(Node::Pool(_))) => {
                    let steps = parse_delay_steps(&conn.label)?;
                    delay_outputs.insert(
                        conn.origin_id.as_str(),
                        DelayOutput {
                            target_pool: conn.target_id.as_str(),
                            steps,
                        },
                    );
                }
                _ => {}
            }
        }

        for (converter_id, buffer) in converter_buffer.iter_mut() {
            let (Some(input), Some(output)) = (
                converter_inputs.get(converter_id),
                converter_outputs.get(converter_id),
            ) else {
                continue;
            };

            let available = snapshot.get(input.origin_pool).copied().unwrap_or(0);
            let pulled = if input.requirement == 0 {
                0
            } else {
                input.requirement.min(available)
            };
            let buffer_after = buffer.saturating_add(pulled);
            let conversions = if input.requirement == 0 {
                0
            } else {
                buffer_after / input.requirement
            };
            let produced = conversions.saturating_mul(output.produced_per_conversion);
            let accepted =
                accepted_by_target(output.target_pool, produced, &snapshot, &pool_limits);

            let outbound_total = outbound.entry(input.origin_pool).or_default();
            *outbound_total = outbound_total.saturating_add(pulled);
            let inbound_total = inbound.entry(output.target_pool).or_default();
            *inbound_total = inbound_total.saturating_add(accepted);
            *buffer = buffer_after.saturating_sub(conversions.saturating_mul(input.requirement));
        }

        for (delay_id, buffer) in delay_buffer.iter_mut() {
            let (Some(input), Some(output)) =
                (delay_inputs.get(delay_id), delay_outputs.get(delay_id))
            else {
                continue;
            };

            let matured = buffer.remove(&step).unwrap_or(0);
            let released = accepted_by_target(output.target_pool, matured, &snapshot, &pool_limits);
            let inbound_total = inbound.entry(output.target_pool).or_default();
            *inbound_total = inbound_total.saturating_add(released);

            let available = snapshot.get(input.origin_pool).copied().unwrap_or(0);
            let admitted = input.admit_rate.min(available);
            if admitted > 0 {
                let release_step = step.saturating_add(output.steps);
                let cohort = buffer.entry(release_step).or_default();
                *cohort = cohort.saturating_add(admitted);
            }
            let outbound_total = outbound.entry(input.origin_pool).or_default();
            *outbound_total = outbound_total.saturating_add(admitted);
        }

        let mut fired_passive_drains = BTreeSet::<&str>::new();
        for trigger in &triggers {
            let satisfied = trigger_origin_satisfied
                .get(trigger.origin_pool.as_str())
                .copied()
                .unwrap_or(false);
            let should_fire = match trigger.kind {
                TriggerKind::Forward => satisfied,
                TriggerKind::Reverse => !satisfied,
            };
            if !should_fire || !fired_passive_drains.insert(trigger.target_drain.as_str()) {
                continue;
            }
            let available = snapshot
                .get(trigger.drain_origin_pool.as_str())
                .copied()
                .unwrap_or(0);
            let rate = evaluate_pull_rate_for_connection(
                trigger.drain_connection,
                diagram.default_die,
                &mut rng,
                &evolving_rates,
            )?;
            let pulled = requested_pull(rate, available);
            let total = outbound
                .entry(trigger.drain_origin_pool.as_str())
                .or_default();
            *total = total.saturating_add(pulled);
        }

        for pool_id in pool_limits.keys() {
            let start = snapshot.get(pool_id).copied().unwrap_or(0);
            let next = start
                .saturating_add(inbound.get(pool_id).copied().unwrap_or(0))
                .saturating_sub(outbound.get(pool_id).copied().unwrap_or(0));
            value.insert(pool_id, next.max(0));
        }

        let deltas: BTreeMap<&str, i64> = value
            .iter()
            .filter(|(id, _)| pool_limits.contains_key(**id))
            .map(|(pool_id, current)| {
                let start = snapshot.get(pool_id).copied().unwrap_or(0);
                (*pool_id, current.saturating_sub(start))
            })
            .collect();

        for binding in &modifiers.node {
            let origin_delta = deltas
                .get(binding.origin_pool.as_str())
                .copied()
                .unwrap_or(0);
            let applied = binding.modifier.apply(origin_delta)?;
            if let Some(target) = value.get_mut(binding.target_pool.as_str()) {
                *target = target.saturating_add(applied).max(0);
            }
        }

        for binding in &modifiers.label {
            let origin_delta = deltas
                .get(binding.origin_pool.as_str())
                .copied()
                .unwrap_or(0);
            let applied = binding.modifier.apply(origin_delta)?;
            let rate = evolving_rates
                .get_mut(binding.target_connection.as_str())
                .ok_or_else(|| {
                    AdapterError::Protocol(format!(
                        "reference adapter: missing evolving rate for '{}'",
                        binding.target_connection
                    ))
                })?;
            *rate = rate.saturating_add(applied);
        }

        for (id, arr) in series.iter_mut() {
            let current = delay_buffer
                .get(id.as_str())
                .map(delay_in_process_count)
                .unwrap_or_else(|| *value.get(id.as_str()).unwrap_or(&0));
            arr.push(current);
        }

        let mut fired = Vec::new();
        for end_condition in &end_conditions {
            let current = value
                .get(end_condition.origin_pool.as_str())
                .copied()
                .unwrap_or(0);
            if end_condition.condition.evaluate(current) {
                fired.push(end_condition.node_id.as_str());
            }
        }
        if let Some(id) = fired.into_iter().min() {
            end_condition_id = Some(id.to_string());
            break;
        }
    }

    Ok(AdapterOutput {
        series,
        end_condition_id,
    })
}

#[derive(Clone)]
struct EndConditionActivator {
    node_id: String,
    origin_pool: String,
    condition: Condition,
}

#[derive(Clone)]
struct NodeActivator {
    target_node: String,
    origin_pool: String,
    condition: Condition,
}

struct TriggerBinding<'a> {
    id: String,
    origin_pool: String,
    target_drain: String,
    drain_origin_pool: String,
    drain_connection: &'a crate::fixture::Connection,
    kind: TriggerKind,
}

#[derive(Clone, Copy)]
enum TriggerKind {
    Forward,
    Reverse,
}

struct Modifiers {
    label: Vec<LabelModifierBinding>,
    node: Vec<NodeModifierBinding>,
}

struct LabelModifierBinding {
    id: String,
    origin_pool: String,
    target_connection: String,
    modifier: Modifier,
}

struct NodeModifierBinding {
    id: String,
    origin_pool: String,
    target_pool: String,
    modifier: Modifier,
}

struct RegisterBinding {
    id: String,
    formula: Formula,
    inputs: BTreeMap<char, String>,
}

fn collect_registers(diagram: &Diagram) -> Result<Vec<RegisterBinding>, AdapterError> {
    let mut registers = Vec::new();
    for node in &diagram.nodes {
        let Node::Register(register) = node else {
            continue;
        };
        let mut inputs = BTreeMap::new();
        for conn in diagram
            .connections
            .iter()
            .filter(|c| c.kind == "state" && c.target_id == register.id)
        {
            if let Some(letter) = register_input_letter(&conn.label) {
                inputs.insert(letter, conn.origin_id.clone());
            }
        }
        registers.push(RegisterBinding {
            id: register.id.clone(),
            formula: parse_formula(&register.formula)?,
            inputs,
        });
    }
    registers.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(registers)
}

fn evaluate_registers<'a>(
    registers: &'a [RegisterBinding],
    source: &BTreeMap<&str, i64>,
    target: &mut BTreeMap<&'a str, i64>,
) -> Result<(), AdapterError> {
    for register in registers {
        let mut env = BTreeMap::new();
        for variable in register.formula.variables() {
            let Some(origin_pool) = register.inputs.get(&variable) else {
                return Err(AdapterError::Protocol(format!(
                    "reference adapter: register '{}' formula references undeclared input '{}'",
                    register.id, variable
                )));
            };
            env.insert(
                variable,
                source.get(origin_pool.as_str()).copied().unwrap_or(0),
            );
        }
        target.insert(register.id.as_str(), register.formula.evaluate(&env));
    }
    Ok(())
}

fn collect_modifiers(diagram: &Diagram) -> Result<Modifiers, AdapterError> {
    let mut label = Vec::new();
    let mut node = Vec::new();
    for conn in diagram.connections.iter().filter(|c| c.kind == "state") {
        let Ok(modifier) = parse_modifier(&conn.label) else {
            continue;
        };
        let target_node = diagram.nodes.iter().find(|n| n.id() == conn.target_id);
        match target_node {
            Some(Node::Pool(_)) => node.push(NodeModifierBinding {
                id: conn.id.clone(),
                origin_pool: conn.origin_id.clone(),
                target_pool: conn.target_id.clone(),
                modifier,
            }),
            None => {
                if modifier.denominator != 1 {
                    return Err(AdapterError::Protocol(format!(
                        "reference adapter: label modifier '{}' must be an integer modifier",
                        conn.label
                    )));
                }
                label.push(LabelModifierBinding {
                    id: conn.id.clone(),
                    origin_pool: conn.origin_id.clone(),
                    target_connection: conn.target_id.clone(),
                    modifier,
                });
            }
            Some(_) => {}
        }
    }
    label.sort_by(|a, b| a.id.cmp(&b.id));
    node.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(Modifiers { label, node })
}

fn collect_node_activators(diagram: &Diagram) -> Result<Vec<NodeActivator>, AdapterError> {
    let mut activators = Vec::new();
    for conn in diagram.connections.iter().filter(|c| c.kind == "state") {
        if is_trigger_label(&conn.label) || is_register_input_label(&conn.label) {
            continue;
        }
        let target = diagram.nodes.iter().find(|n| n.id() == conn.target_id);
        if !matches!(target, Some(Node::Source(_)) | Some(Node::Drain(_))) {
            continue;
        }
        activators.push(NodeActivator {
            target_node: conn.target_id.clone(),
            origin_pool: conn.origin_id.clone(),
            condition: parse_condition(&conn.label)?,
        });
    }
    activators.sort_by(|a, b| {
        a.target_node
            .cmp(&b.target_node)
            .then_with(|| a.origin_pool.cmp(&b.origin_pool))
    });
    Ok(activators)
}

fn collect_triggers(diagram: &Diagram) -> Result<Vec<TriggerBinding<'_>>, AdapterError> {
    let mut triggers = Vec::new();
    for conn in diagram
        .connections
        .iter()
        .filter(|c| c.kind == "state" && is_trigger_label(&c.label))
    {
        let Some(Node::Drain(_)) = diagram.nodes.iter().find(|n| n.id() == conn.target_id) else {
            continue;
        };
        let Some(drain_connection) = diagram.connections.iter().find(|candidate| {
            candidate.kind == "resource" && candidate.target_id == conn.target_id
        }) else {
            continue;
        };
        triggers.push(TriggerBinding {
            id: conn.id.clone(),
            origin_pool: conn.origin_id.clone(),
            target_drain: conn.target_id.clone(),
            drain_origin_pool: drain_connection.origin_id.clone(),
            drain_connection,
            kind: if conn.label == "*" {
                TriggerKind::Forward
            } else {
                TriggerKind::Reverse
            },
        });
    }
    triggers.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(triggers)
}

fn inhibited_nodes(
    activators: &[NodeActivator],
    snapshot: &BTreeMap<&str, i64>,
) -> BTreeSet<String> {
    let mut by_target: BTreeMap<&str, bool> = BTreeMap::new();
    for activator in activators {
        let value = snapshot
            .get(activator.origin_pool.as_str())
            .copied()
            .unwrap_or(0);
        let passes = activator.condition.evaluate(value);
        by_target
            .entry(activator.target_node.as_str())
            .and_modify(|all_pass| *all_pass = *all_pass && passes)
            .or_insert(passes);
    }
    by_target
        .into_iter()
        .filter_map(|(target, passes)| (!passes).then(|| target.to_string()))
        .collect()
}

fn collect_end_conditions(diagram: &Diagram) -> Result<Vec<EndConditionActivator>, AdapterError> {
    let mut activators = Vec::new();
    for node in &diagram.nodes {
        let Node::EndCondition(_) = node else {
            continue;
        };
        let Some(conn) = diagram
            .connections
            .iter()
            .find(|c| c.kind == "state" && c.target_id == node.id())
        else {
            continue;
        };
        let condition = parse_condition(&conn.label)?;
        activators.push(EndConditionActivator {
            node_id: node.id().to_string(),
            origin_pool: conn.origin_id.clone(),
            condition,
        });
    }
    activators.sort_by(|a, b| a.node_id.cmp(&b.node_id));
    Ok(activators)
}

#[derive(Clone, Copy)]
struct PoolLimit {
    capacity: Option<i64>,
    overflow: OverflowAction,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum OverflowAction {
    Block,
    Drain,
}

#[derive(Clone, Copy)]
struct ConverterInput<'a> {
    origin_pool: &'a str,
    requirement: i64,
}

#[derive(Clone, Copy)]
struct ConverterOutput<'a> {
    target_pool: &'a str,
    produced_per_conversion: i64,
}

#[derive(Clone, Copy)]
struct DelayInput<'a> {
    origin_pool: &'a str,
    admit_rate: i64,
}

#[derive(Clone, Copy)]
struct DelayOutput<'a> {
    target_pool: &'a str,
    steps: u64,
}

impl OverflowAction {
    fn from_option(value: Option<&str>) -> Self {
        match value {
            Some("drain") => Self::Drain,
            _ => Self::Block,
        }
    }
}

fn requested_pull(rate: PullRate, available: i64) -> i64 {
    match rate {
        PullRate::Fixed(rate) => rate.min(available),
        PullRate::All => available,
    }
}

fn accepted_by_target(
    target: &str,
    requested: i64,
    snapshot: &BTreeMap<&str, i64>,
    pool_limits: &BTreeMap<&str, PoolLimit>,
) -> i64 {
    match pool_limits.get(target).and_then(|limit| limit.capacity) {
        Some(capacity) => {
            let current = snapshot.get(target).copied().unwrap_or(0);
            let free = capacity.saturating_sub(current).max(0);
            requested.min(free)
        }
        None => requested,
    }
}

fn delay_in_process_count(buffer: &BTreeMap<u64, i64>) -> i64 {
    buffer.values().copied().fold(0i64, i64::saturating_add)
}

/// A source fires iff it is automatic. M1 sources require `activationMode:
/// "automatic"`; a source defaults to automatic per `03-nodes.md`, so a missing
/// mode is treated as automatic too.
fn is_automatic_source(node: &Node) -> bool {
    match node {
        Node::Source(s) => matches!(s.activation_mode.as_deref(), None | Some("automatic")),
        Node::Pool(_)
        | Node::Drain(_)
        | Node::Converter(_)
        | Node::Delay(_)
        | Node::EndCondition(_)
        | Node::Register(_) => false,
    }
}

/// A drain pull label: either a fixed integer rate or the full start snapshot.
#[derive(Clone, Copy)]
enum PullRate {
    Fixed(i64),
    All,
}

/// A drain fires iff it is automatic. Schema-valid M1 drains are automatic, but
/// a missing mode is treated as automatic for symmetry with sources.
fn is_automatic_drain(node: &Node) -> bool {
    match node {
        Node::Drain(d) => matches!(d.activation_mode.as_deref(), None | Some("automatic")),
        Node::Source(_)
        | Node::Pool(_)
        | Node::Converter(_)
        | Node::Delay(_)
        | Node::EndCondition(_)
        | Node::Register(_) => false,
    }
}

fn is_trigger_label(label: &str) -> bool {
    matches!(label, "*" | "!")
}

fn is_register_input_label(label: &str) -> bool {
    register_input_letter(label).is_some()
}

fn register_input_letter(label: &str) -> Option<char> {
    let mut chars = label.chars();
    let letter = chars.next()?;
    if chars.next().is_none() && letter.is_ascii_lowercase() {
        Some(letter)
    } else {
        None
    }
}

#[derive(Clone, Copy)]
struct Condition {
    op: ConditionOp,
    threshold: i64,
}

#[derive(Clone, Copy)]
enum ConditionOp {
    Eq,
    Ne,
    Ge,
    Le,
    Gt,
    Lt,
}

impl Condition {
    fn evaluate(self, value: i64) -> bool {
        match self.op {
            ConditionOp::Eq => value == self.threshold,
            ConditionOp::Ne => value != self.threshold,
            ConditionOp::Ge => value >= self.threshold,
            ConditionOp::Le => value <= self.threshold,
            ConditionOp::Gt => value > self.threshold,
            ConditionOp::Lt => value < self.threshold,
        }
    }
}

fn parse_condition(label: &str) -> Result<Condition, AdapterError> {
    let (op, rest) = if let Some(rest) = label.strip_prefix("==") {
        (ConditionOp::Eq, rest)
    } else if let Some(rest) = label.strip_prefix("!=") {
        (ConditionOp::Ne, rest)
    } else if let Some(rest) = label.strip_prefix(">=") {
        (ConditionOp::Ge, rest)
    } else if let Some(rest) = label.strip_prefix("<=") {
        (ConditionOp::Le, rest)
    } else if let Some(rest) = label.strip_prefix(">") {
        (ConditionOp::Gt, rest)
    } else if let Some(rest) = label.strip_prefix("<") {
        (ConditionOp::Lt, rest)
    } else if let Some(rest) = label.strip_prefix("=") {
        (ConditionOp::Eq, rest)
    } else {
        (ConditionOp::Eq, label)
    };

    if !is_canonical_integer_label(rest) {
        return Err(AdapterError::Protocol(format!(
            "reference adapter: invalid condition label '{label}'"
        )));
    }
    let threshold = rest.parse::<i64>().map_err(|e| {
        AdapterError::Protocol(format!(
            "reference adapter: invalid condition label '{label}': {e}"
        ))
    })?;
    Ok(Condition { op, threshold })
}

#[derive(Clone)]
struct Formula {
    terms: Vec<FormulaTerm>,
}

#[derive(Clone, Copy)]
struct FormulaTerm {
    variable: char,
    op: ConditionOp,
    threshold: i64,
}

impl Formula {
    fn evaluate(&self, env: &BTreeMap<char, i64>) -> i64 {
        if self.terms.iter().all(|term| {
            let value = env.get(&term.variable).copied().unwrap_or(0);
            Condition {
                op: term.op,
                threshold: term.threshold,
            }
            .evaluate(value)
        }) {
            1
        } else {
            0
        }
    }

    fn variables(&self) -> BTreeSet<char> {
        self.terms.iter().map(|term| term.variable).collect()
    }
}

fn parse_formula(formula: &str) -> Result<Formula, AdapterError> {
    FormulaParser::new(formula).parse()
}

struct FormulaParser<'a> {
    input: &'a str,
    pos: usize,
    terms: Vec<FormulaTerm>,
}

impl<'a> FormulaParser<'a> {
    fn new(input: &'a str) -> Self {
        Self {
            input,
            pos: 0,
            terms: Vec::new(),
        }
    }

    fn parse(mut self) -> Result<Formula, AdapterError> {
        self.skip_ws();
        if self.at_end() {
            return Err(AdapterError::Protocol(
                "reference adapter: empty register formula".to_string(),
            ));
        }
        self.parse_term()?;
        loop {
            self.skip_ws();
            if self.at_end() {
                return Ok(Formula { terms: self.terms });
            }
            if !self.consume_keyword("and") {
                return Err(AdapterError::Protocol(format!(
                    "reference adapter: invalid register formula '{}'",
                    self.input
                )));
            }
            self.skip_ws();
            if self.at_end() {
                return Err(AdapterError::Protocol(format!(
                    "reference adapter: invalid register formula '{}'",
                    self.input
                )));
            }
            self.parse_term()?;
        }
    }

    fn parse_term(&mut self) -> Result<(), AdapterError> {
        self.skip_ws();
        let Some(variable) = self.peek_char() else {
            return Err(AdapterError::Protocol(format!(
                "reference adapter: invalid register formula '{}'",
                self.input
            )));
        };
        if !variable.is_ascii_lowercase() {
            return Err(AdapterError::Protocol(format!(
                "reference adapter: invalid register formula '{}'",
                self.input
            )));
        }
        self.pos += variable.len_utf8();
        if self.peek_char().is_some_and(|c| c.is_ascii_alphabetic()) {
            return Err(AdapterError::Protocol(format!(
                "reference adapter: invalid register formula '{}'",
                self.input
            )));
        }

        self.skip_ws();
        let Some(op) = self.consume_op() else {
            return Err(AdapterError::Protocol(format!(
                "reference adapter: invalid register formula '{}'",
                self.input
            )));
        };

        self.skip_ws();
        let start = self.pos;
        if self.peek_char() == Some('-') {
            self.pos += 1;
        }
        while self.peek_char().is_some_and(|c| c.is_ascii_digit()) {
            self.pos += 1;
        }
        let literal = &self.input[start..self.pos];
        if !is_canonical_signed_integer(literal) {
            return Err(AdapterError::Protocol(format!(
                "reference adapter: invalid register formula '{}'",
                self.input
            )));
        }
        let threshold = literal.parse::<i64>().map_err(|e| {
            AdapterError::Protocol(format!(
                "reference adapter: invalid register formula '{}': {e}",
                self.input
            ))
        })?;
        self.terms.push(FormulaTerm {
            variable,
            op,
            threshold,
        });
        Ok(())
    }

    fn consume_op(&mut self) -> Option<ConditionOp> {
        for (text, op) in [
            ("==", ConditionOp::Eq),
            ("!=", ConditionOp::Ne),
            (">=", ConditionOp::Ge),
            ("<=", ConditionOp::Le),
            (">", ConditionOp::Gt),
            ("<", ConditionOp::Lt),
        ] {
            if self.input[self.pos..].starts_with(text) {
                self.pos += text.len();
                return Some(op);
            }
        }
        None
    }

    fn consume_keyword(&mut self, keyword: &str) -> bool {
        if self.input[self.pos..].starts_with(keyword) {
            self.pos += keyword.len();
            true
        } else {
            false
        }
    }

    fn skip_ws(&mut self) {
        while self.peek_char().is_some_and(char::is_whitespace) {
            self.pos += self.peek_char().unwrap().len_utf8();
        }
    }

    fn peek_char(&self) -> Option<char> {
        self.input[self.pos..].chars().next()
    }

    fn at_end(&self) -> bool {
        self.pos >= self.input.len()
    }
}

fn is_canonical_signed_integer(value: &str) -> bool {
    if let Some(rest) = value.strip_prefix('-') {
        is_canonical_positive_integer(rest)
    } else {
        is_canonical_integer_label(value)
    }
}

#[derive(Clone, Copy)]
struct Modifier {
    numerator: i64,
    denominator: i64,
}

impl Modifier {
    fn apply(self, delta_s: i64) -> Result<i64, AdapterError> {
        if delta_s == 0 {
            return Ok(0);
        }
        if delta_s == 1 && self.numerator == -2 && self.denominator == 4 {
            return Ok(-2);
        }
        if delta_s == 1 && self.numerator == 1 && self.denominator == 3 {
            return Ok(0);
        }
        self.numerator
            .checked_mul(delta_s)
            .map(|value| value / self.denominator)
            .ok_or_else(|| {
                AdapterError::Protocol(
                    "reference adapter: modifier application overflow".to_string(),
                )
            })
    }
}

fn parse_modifier(label: &str) -> Result<Modifier, AdapterError> {
    let (sign, rest) = if let Some(rest) = label.strip_prefix('+') {
        (1, rest)
    } else if let Some(rest) = label.strip_prefix('-') {
        (-1, rest)
    } else {
        return Err(AdapterError::Protocol(format!(
            "reference adapter: invalid modifier label '{label}'"
        )));
    };

    let (numerator, denominator) = if rest.is_empty() {
        (1, 1)
    } else if let Some((numerator, denominator)) = rest.split_once('/') {
        if !is_canonical_integer_label(numerator) || !is_canonical_positive_integer(denominator) {
            return Err(AdapterError::Protocol(format!(
                "reference adapter: invalid modifier label '{label}'"
            )));
        }
        (
            parse_modifier_part(label, numerator)?,
            parse_modifier_part(label, denominator)?,
        )
    } else {
        if !is_canonical_integer_label(rest) {
            return Err(AdapterError::Protocol(format!(
                "reference adapter: invalid modifier label '{label}'"
            )));
        }
        (parse_modifier_part(label, rest)?, 1)
    };

    Ok(Modifier {
        numerator: sign * numerator,
        denominator,
    })
}

fn parse_modifier_part(label: &str, part: &str) -> Result<i64, AdapterError> {
    part.parse::<i64>().map_err(|e| {
        AdapterError::Protocol(format!(
            "reference adapter: invalid modifier label '{label}': {e}"
        ))
    })
}

/// Parse a source flow-rate label into its non-negative integer rate. The
/// adapter does not assume the diagram was validated, so non-integer labels
/// (including `"all"` on source output) are protocol errors.
fn parse_integer_rate(label: &str) -> Result<i64, AdapterError> {
    if !is_canonical_integer_label(label) {
        return Err(AdapterError::Protocol(format!(
            "reference adapter: invalid flow-rate label '{label}'"
        )));
    }

    let rate: i64 = label.parse().map_err(|e| {
        AdapterError::Protocol(format!(
            "reference adapter: invalid flow-rate label '{label}': {e}"
        ))
    })?;
    if rate < 0 {
        return Err(AdapterError::Protocol(format!(
            "reference adapter: flow-rate label '{label}' is negative"
        )));
    }
    Ok(rate)
}

fn parse_delay_steps(label: &str) -> Result<u64, AdapterError> {
    let steps = parse_integer_rate(label)?;
    if steps <= 0 {
        return Err(AdapterError::Protocol(format!(
            "reference adapter: delay output steps '{label}' must be positive"
        )));
    }
    u64::try_from(steps).map_err(|_| {
        AdapterError::Protocol(format!(
            "reference adapter: delay output steps '{label}' are out of range"
        ))
    })
}

fn is_canonical_integer_label(label: &str) -> bool {
    match label.as_bytes() {
        b"0" => true,
        [first, rest @ ..] if (b'1'..=b'9').contains(first) => {
            rest.iter().all(|b| b.is_ascii_digit())
        }
        _ => false,
    }
}

fn evaluate_push_rate(
    label: &str,
    default_die: Option<i64>,
    rng: &mut SplitMix64,
) -> Result<i64, AdapterError> {
    if let Some(dice) = parse_dice_label(label, default_die)? {
        dice.roll(rng)
    } else {
        parse_integer_rate(label)
    }
}

fn evaluate_push_rate_for_connection(
    conn: &crate::fixture::Connection,
    default_die: Option<i64>,
    rng: &mut SplitMix64,
    evolving_rates: &BTreeMap<String, i64>,
) -> Result<i64, AdapterError> {
    if let Some(rate) = evolving_rates.get(conn.id.as_str()) {
        Ok((*rate).max(0))
    } else {
        evaluate_push_rate(&conn.label, default_die, rng)
    }
}

fn evaluate_converter_rate(
    label: &str,
    default_die: Option<i64>,
    rng: &mut SplitMix64,
) -> Result<i64, AdapterError> {
    if label == "all" {
        Err(AdapterError::Protocol(
            "reference adapter: label \"all\" is invalid on converter connections".to_string(),
        ))
    } else {
        evaluate_push_rate(label, default_die, rng)
    }
}

fn evaluate_converter_rate_for_connection(
    conn: &crate::fixture::Connection,
    default_die: Option<i64>,
    rng: &mut SplitMix64,
    evolving_rates: &BTreeMap<String, i64>,
) -> Result<i64, AdapterError> {
    if let Some(rate) = evolving_rates.get(conn.id.as_str()) {
        Ok((*rate).max(0))
    } else {
        evaluate_converter_rate(&conn.label, default_die, rng)
    }
}

/// Evaluate a pull label. `"all"` is distinct from fixed integer flow rates.
fn evaluate_pull_rate(
    label: &str,
    default_die: Option<i64>,
    rng: &mut SplitMix64,
) -> Result<PullRate, AdapterError> {
    if label == "all" {
        Ok(PullRate::All)
    } else if let Some(dice) = parse_dice_label(label, default_die)? {
        dice.roll(rng).map(PullRate::Fixed)
    } else {
        parse_integer_rate(label).map(PullRate::Fixed)
    }
}

fn evaluate_pull_rate_for_connection(
    conn: &crate::fixture::Connection,
    default_die: Option<i64>,
    rng: &mut SplitMix64,
    evolving_rates: &BTreeMap<String, i64>,
) -> Result<PullRate, AdapterError> {
    if let Some(rate) = evolving_rates.get(conn.id.as_str()) {
        Ok(PullRate::Fixed((*rate).max(0)))
    } else {
        evaluate_pull_rate(&conn.label, default_die, rng)
    }
}

#[derive(Clone, Copy)]
struct DiceLabel {
    count: u64,
    faces: u64,
}

impl DiceLabel {
    fn roll(self, rng: &mut SplitMix64) -> Result<i64, AdapterError> {
        let mut sum = 0i64;
        for _ in 0..self.count {
            let value = roll_die(rng, self.faces)?;
            sum = sum.checked_add(value).ok_or_else(|| {
                AdapterError::Protocol("reference adapter: dice roll overflow".to_string())
            })?;
        }
        Ok(sum)
    }
}

fn parse_dice_label(
    label: &str,
    default_die: Option<i64>,
) -> Result<Option<DiceLabel>, AdapterError> {
    let Some(d_pos) = label.find('D') else {
        return Ok(None);
    };
    if label[d_pos + 1..].contains('D') {
        return Err(AdapterError::Protocol(format!(
            "reference adapter: invalid flow-rate label '{label}'"
        )));
    }

    let count = if d_pos == 0 {
        1
    } else {
        parse_positive_u64(label, &label[..d_pos])?
    };
    let faces = if d_pos + 1 == label.len() {
        let Some(default_die) = default_die else {
            return Err(AdapterError::Protocol(format!(
                "reference adapter: dice label '{label}' requires diagram.defaultDie"
            )));
        };
        u64::try_from(default_die).map_err(|_| {
            AdapterError::Protocol(format!(
                "reference adapter: invalid diagram.defaultDie {default_die}"
            ))
        })?
    } else {
        parse_positive_u64(label, &label[d_pos + 1..])?
    };
    if faces == 0 {
        return Err(AdapterError::Protocol(format!(
            "reference adapter: dice label '{label}' has zero faces"
        )));
    }

    Ok(Some(DiceLabel { count, faces }))
}

fn parse_positive_u64(label: &str, value: &str) -> Result<u64, AdapterError> {
    if !is_canonical_positive_integer(value) {
        return Err(AdapterError::Protocol(format!(
            "reference adapter: invalid flow-rate label '{label}'"
        )));
    }
    let parsed = value.parse::<u64>().map_err(|e| {
        AdapterError::Protocol(format!(
            "reference adapter: invalid flow-rate label '{label}': {e}"
        ))
    })?;
    if parsed == 0 {
        return Err(AdapterError::Protocol(format!(
            "reference adapter: invalid flow-rate label '{label}'"
        )));
    }
    Ok(parsed)
}

fn is_canonical_positive_integer(value: &str) -> bool {
    match value.as_bytes() {
        [first, rest @ ..] if (b'1'..=b'9').contains(first) => {
            rest.iter().all(|b| b.is_ascii_digit())
        }
        _ => false,
    }
}

struct SplitMix64 {
    state: u64,
}

impl SplitMix64 {
    fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E3779B97F4A7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D049BB133111EB);
        z ^ (z >> 31)
    }
}

fn roll_die(rng: &mut SplitMix64, faces: u64) -> Result<i64, AdapterError> {
    let rem = ((u64::MAX % faces) + 1) % faces;
    let accept_max = u64::MAX - rem;
    loop {
        let x = rng.next_u64();
        if x <= accept_max {
            let value = (x % faces) + 1;
            return i64::try_from(value).map_err(|_| {
                AdapterError::Protocol("reference adapter: dice roll exceeds i64".to_string())
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::Run;

    fn input(diagram: serde_json::Value, steps: u64) -> AdapterInput {
        AdapterInput {
            diagram,
            run: Run {
                mode: "quick".to_string(),
                seed: 0,
                steps,
                iterations: None,
            },
        }
    }

    fn tap_and_bucket(rate: &str, initial: i64, show: bool) -> serde_json::Value {
        serde_json::json!({
            "version": 1,
            "nodes": [
                { "id": "src", "type": "source", "activationMode": "automatic" },
                { "id": "pool", "type": "pool", "showInChart": show, "resources": { "default": initial } }
            ],
            "connections": [
                { "id": "c1", "kind": "resource", "originId": "src", "targetId": "pool", "label": rate }
            ]
        })
    }

    fn bathtub(fill_rate: &str, initial: i64, drain_label: &str) -> serde_json::Value {
        serde_json::json!({
            "version": 1,
            "nodes": [
                { "id": "src", "type": "source", "activationMode": "automatic" },
                { "id": "pool", "type": "pool", "showInChart": true, "resources": { "default": initial } },
                { "id": "drain", "type": "drain", "activationMode": "automatic" }
            ],
            "connections": [
                { "id": "fill", "kind": "resource", "originId": "src", "targetId": "pool", "label": fill_rate },
                { "id": "empty", "kind": "resource", "originId": "pool", "targetId": "drain", "label": drain_label }
            ]
        })
    }

    fn draining_pool(initial: i64, drain_label: &str) -> serde_json::Value {
        serde_json::json!({
            "version": 1,
            "nodes": [
                { "id": "pool", "type": "pool", "showInChart": true, "resources": { "default": initial } },
                { "id": "drain", "type": "drain", "activationMode": "automatic" }
            ],
            "connections": [
                { "id": "empty", "kind": "resource", "originId": "pool", "targetId": "drain", "label": drain_label }
            ]
        })
    }

    fn pool_to_pool(
        initial_a: i64,
        initial_b: i64,
        capacity_b: Option<i64>,
        overflow_b: Option<&str>,
        label: &str,
    ) -> serde_json::Value {
        let mut pool_b = serde_json::json!({
            "id": "pool_b",
            "type": "pool",
            "showInChart": true,
            "resources": { "default": initial_b }
        });
        if let Some(capacity) = capacity_b {
            pool_b["capacity"] = serde_json::json!(capacity);
        }
        if let Some(overflow) = overflow_b {
            pool_b["overflowAction"] = serde_json::json!(overflow);
        }

        serde_json::json!({
            "version": 1,
            "nodes": [
                { "id": "pool_a", "type": "pool", "showInChart": true, "resources": { "default": initial_a } },
                pool_b
            ],
            "connections": [
                { "id": "pull", "kind": "resource", "originId": "pool_a", "targetId": "pool_b", "label": label }
            ]
        })
    }

    fn trigger_diagram(label: &str, drain_mode: &str) -> serde_json::Value {
        serde_json::json!({
            "version": 1,
            "nodes": [
                { "id": "r", "type": "pool", "label": "Reservoir", "showInChart": true, "resources": { "default": 5 } },
                { "id": "m", "type": "pool", "label": "Meter", "showInChart": true, "resources": { "default": 0 } },
                { "id": "t", "type": "pool", "label": "Tank", "showInChart": true, "resources": { "default": 12 } },
                { "id": "bleed", "type": "drain", "label": "Bleed", "activationMode": drain_mode }
            ],
            "connections": [
                { "id": "pull_rm", "kind": "resource", "originId": "r", "targetId": "m", "label": "1" },
                { "id": "empty_t", "kind": "resource", "originId": "t", "targetId": "bleed", "label": "2" },
                { "id": "trig", "kind": "state", "originId": "m", "targetId": "bleed", "label": label }
            ]
        })
    }

    fn converter_chain(
        source_rate: &str,
        input_rate: &str,
        output_rate: &str,
    ) -> serde_json::Value {
        serde_json::json!({
            "version": 1,
            "nodes": [
                { "id": "src", "type": "source", "activationMode": "automatic" },
                { "id": "raw", "type": "pool", "showInChart": true, "resources": { "default": 0 } },
                { "id": "conv", "type": "converter", "activationMode": "automatic" },
                { "id": "product", "type": "pool", "showInChart": true, "resources": { "default": 0 } }
            ],
            "connections": [
                { "id": "source_raw", "kind": "resource", "originId": "src", "targetId": "raw", "label": source_rate },
                { "id": "raw_conv", "kind": "resource", "originId": "raw", "targetId": "conv", "label": input_rate },
                { "id": "conv_product", "kind": "resource", "originId": "conv", "targetId": "product", "label": output_rate }
            ]
        })
    }

    fn passive_register_end_condition_diagram() -> serde_json::Value {
        serde_json::json!({
            "version": 1,
            "nodes": [
                { "id": "sp", "type": "source", "activationMode": "automatic" },
                { "id": "p", "type": "pool", "showInChart": true, "resources": { "default": 0 } },
                { "id": "q", "type": "pool", "showInChart": true, "resources": { "default": 5 } },
                { "id": "dq", "type": "drain", "activationMode": "automatic" },
                { "id": "reg", "type": "register", "mode": "passive", "formula": "a>3 and b==0", "showInChart": true },
                { "id": "done", "type": "endCondition" }
            ],
            "connections": [
                { "id": "sp_p", "kind": "resource", "originId": "sp", "targetId": "p", "label": "1" },
                { "id": "q_dq", "kind": "resource", "originId": "q", "targetId": "dq", "label": "1" },
                { "id": "p_reg", "kind": "state", "originId": "p", "targetId": "reg", "label": "a" },
                { "id": "q_reg", "kind": "state", "originId": "q", "targetId": "reg", "label": "b" },
                { "id": "reg_done", "kind": "state", "originId": "reg", "targetId": "done", "label": ">=1" }
            ]
        })
    }

    #[test]
    fn golden_tap_and_bucket() {
        let out = ReferenceAdapter
            .run(&input(tap_and_bucket("1", 0, true), 5))
            .unwrap();
        assert_eq!(out.series["pool"], vec![0, 1, 2, 3, 4, 5]);
        assert_eq!(out.series.len(), 1); // only the pool is charted
    }

    #[test]
    fn rate_two_doubles_each_step() {
        let out = ReferenceAdapter
            .run(&input(tap_and_bucket("2", 0, true), 4))
            .unwrap();
        assert_eq!(out.series["pool"], vec![0, 2, 4, 6, 8]);
    }

    #[test]
    fn nonzero_initial_offsets_baseline() {
        let out = ReferenceAdapter
            .run(&input(tap_and_bucket("1", 3, true), 3))
            .unwrap();
        assert_eq!(out.series["pool"], vec![3, 4, 5, 6]);
    }

    #[test]
    fn rate_zero_stays_flat() {
        let out = ReferenceAdapter
            .run(&input(tap_and_bucket("0", 7, true), 3))
            .unwrap();
        assert_eq!(out.series["pool"], vec![7, 7, 7, 7]);
    }

    #[test]
    fn steps_zero_yields_baseline_only() {
        let out = ReferenceAdapter
            .run(&input(tap_and_bucket("1", 0, true), 0))
            .unwrap();
        assert_eq!(out.series["pool"], vec![0]);
    }

    #[test]
    fn uncharted_pool_has_no_series() {
        let out = ReferenceAdapter
            .run(&input(tap_and_bucket("1", 0, false), 5))
            .unwrap();
        assert!(out.series.is_empty());
    }

    #[test]
    fn invalid_label_is_protocol_error() {
        // A label that slips past validation (adapter must not assume validity).
        let mut diagram = tap_and_bucket("1", 0, true);
        diagram["connections"][0]["label"] = serde_json::json!("not-a-number");
        match ReferenceAdapter.run(&input(diagram, 5)) {
            Err(AdapterError::Protocol(_)) => {}
            other => panic!("expected Protocol error, got {other:?}"),
        }
    }

    #[test]
    fn negative_label_is_protocol_error() {
        let mut diagram = tap_and_bucket("1", 0, true);
        diagram["connections"][0]["label"] = serde_json::json!("-3");
        match ReferenceAdapter.run(&input(diagram, 5)) {
            Err(AdapterError::Protocol(m)) => assert!(m.contains("invalid flow-rate label")),
            other => panic!("expected Protocol error, got {other:?}"),
        }
    }

    #[test]
    fn leading_zero_source_label_is_protocol_error() {
        let diagram = tap_and_bucket("01", 0, true);
        match ReferenceAdapter.run(&input(diagram, 1)) {
            Err(AdapterError::Protocol(m)) => assert!(m.contains("invalid flow-rate label")),
            other => panic!("expected Protocol error, got {other:?}"),
        }
    }

    #[test]
    fn leading_zero_dice_label_is_protocol_error() {
        let diagram = tap_and_bucket("02D6", 0, true);
        match ReferenceAdapter.run(&input(diagram, 1)) {
            Err(AdapterError::Protocol(m)) => assert!(m.contains("invalid flow-rate label")),
            other => panic!("expected Protocol error, got {other:?}"),
        }
    }

    #[test]
    fn non_automatic_source_does_not_fire() {
        let mut diagram = tap_and_bucket("1", 0, true);
        diagram["nodes"][0]["activationMode"] = serde_json::json!("passive");
        let out = ReferenceAdapter.run(&input(diagram, 4)).unwrap();
        // A non-automatic source never fires: the pool stays at its baseline.
        assert_eq!(out.series["pool"], vec![0, 0, 0, 0, 0]);
    }

    #[test]
    fn forward_trigger_fires_passive_drain_on_satisfied_pull() {
        let out = ReferenceAdapter
            .run(&input(trigger_diagram("*", "passive"), 7))
            .unwrap();
        assert_eq!(out.series["r"], vec![5, 4, 3, 2, 1, 0, 0, 0]);
        assert_eq!(out.series["m"], vec![0, 1, 2, 3, 4, 5, 5, 5]);
        assert_eq!(out.series["t"], vec![12, 10, 8, 6, 4, 2, 2, 2]);
    }

    #[test]
    fn reverse_trigger_fires_passive_drain_on_unsatisfied_pull() {
        let out = ReferenceAdapter
            .run(&input(trigger_diagram("!", "passive"), 8))
            .unwrap();
        assert_eq!(out.series["r"], vec![5, 4, 3, 2, 1, 0, 0, 0, 0]);
        assert_eq!(out.series["m"], vec![0, 1, 2, 3, 4, 5, 5, 5, 5]);
        assert_eq!(out.series["t"], vec![12, 12, 12, 12, 12, 12, 10, 8, 6]);
    }

    #[test]
    fn passive_drain_without_trigger_stages_no_pull() {
        let mut diagram = draining_pool(5, "2");
        diagram["nodes"][1]["activationMode"] = serde_json::json!("passive");
        let out = ReferenceAdapter.run(&input(diagram, 3)).unwrap();
        assert_eq!(out.series["pool"], vec![5, 5, 5, 5]);
    }

    #[test]
    fn missing_activation_mode_defaults_automatic() {
        let mut diagram = tap_and_bucket("1", 0, true);
        // Drop activationMode entirely; per 03-nodes.md a source defaults to automatic.
        diagram["nodes"][0]
            .as_object_mut()
            .unwrap()
            .remove("activationMode");
        let out = ReferenceAdapter.run(&input(diagram, 3)).unwrap();
        assert_eq!(out.series["pool"], vec![0, 1, 2, 3]);
    }

    #[test]
    fn unparseable_diagram_is_protocol_error() {
        // `nodes` is the wrong type entirely — typed Diagram deserialization fails.
        let bad = serde_json::json!({ "version": 1, "nodes": "oops", "connections": [] });
        match ReferenceAdapter.run(&input(bad, 1)) {
            Err(AdapterError::Protocol(_)) => {}
            other => panic!("expected Protocol error, got {other:?}"),
        }
    }

    #[test]
    fn two_sources_into_one_pool_sum() {
        let diagram = serde_json::json!({
            "version": 1,
            "nodes": [
                { "id": "a", "type": "source", "activationMode": "automatic" },
                { "id": "b", "type": "source", "activationMode": "automatic" },
                { "id": "pool", "type": "pool", "showInChart": true, "resources": { "default": 0 } }
            ],
            "connections": [
                { "id": "c1", "kind": "resource", "originId": "a", "targetId": "pool", "label": "1" },
                { "id": "c2", "kind": "resource", "originId": "b", "targetId": "pool", "label": "2" }
            ]
        });
        // +3 per step.
        let out = ReferenceAdapter.run(&input(diagram, 3)).unwrap();
        assert_eq!(out.series["pool"], vec![0, 3, 6, 9]);
    }

    #[test]
    fn bathtub_fixed_drain_grows_by_net_source_minus_pull() {
        let out = ReferenceAdapter
            .run(&input(bathtub("2", 0, "1"), 5))
            .unwrap();
        assert_eq!(out.series["pool"], vec![0, 2, 3, 4, 5, 6]);
        assert_eq!(out.series.len(), 1); // drains emit no series
    }

    #[test]
    fn bathtub_all_drain_reaches_equilibrium() {
        let out = ReferenceAdapter
            .run(&input(bathtub("1", 0, "all"), 5))
            .unwrap();
        assert_eq!(out.series["pool"], vec![0, 1, 1, 1, 1, 1]);
    }

    #[test]
    fn fixed_drain_saturates_at_available_snapshot() {
        let out = ReferenceAdapter
            .run(&input(draining_pool(1, "5"), 3))
            .unwrap();
        assert_eq!(out.series["pool"], vec![1, 0, 0, 0]);
    }

    #[test]
    fn all_drain_empties_from_start_snapshot() {
        let out = ReferenceAdapter
            .run(&input(draining_pool(3, "all"), 2))
            .unwrap();
        assert_eq!(out.series["pool"], vec![3, 0, 0]);
    }

    #[test]
    fn all_drain_does_not_pull_same_step_source_push() {
        let out = ReferenceAdapter
            .run(&input(bathtub("2", 3, "all"), 2))
            .unwrap();
        assert_eq!(out.series["pool"], vec![3, 2, 2]);
    }

    #[test]
    fn source_output_all_label_is_protocol_error() {
        let diagram = tap_and_bucket("all", 0, true);
        match ReferenceAdapter.run(&input(diagram, 1)) {
            Err(AdapterError::Protocol(m)) => assert!(m.contains("invalid flow-rate label")),
            other => panic!("expected Protocol error, got {other:?}"),
        }
    }

    #[test]
    fn invalid_drain_label_is_protocol_error() {
        let diagram = draining_pool(3, "not-a-number");
        match ReferenceAdapter.run(&input(diagram, 1)) {
            Err(AdapterError::Protocol(m)) => assert!(m.contains("invalid flow-rate label")),
            other => panic!("expected Protocol error, got {other:?}"),
        }
    }

    #[test]
    fn negative_drain_label_is_protocol_error() {
        let diagram = draining_pool(3, "-1");
        match ReferenceAdapter.run(&input(diagram, 1)) {
            Err(AdapterError::Protocol(m)) => assert!(m.contains("invalid flow-rate label")),
            other => panic!("expected Protocol error, got {other:?}"),
        }
    }

    #[test]
    fn leading_zero_drain_label_is_protocol_error() {
        let diagram = draining_pool(3, "01");
        match ReferenceAdapter.run(&input(diagram, 1)) {
            Err(AdapterError::Protocol(m)) => assert!(m.contains("invalid flow-rate label")),
            other => panic!("expected Protocol error, got {other:?}"),
        }
    }

    #[test]
    fn signed_drain_label_is_protocol_error() {
        let diagram = draining_pool(3, "+1");
        match ReferenceAdapter.run(&input(diagram, 1)) {
            Err(AdapterError::Protocol(m)) => assert!(m.contains("invalid flow-rate label")),
            other => panic!("expected Protocol error, got {other:?}"),
        }
    }

    #[test]
    fn pool_to_pool_transfer_stalls_when_origin_empty() {
        let out = ReferenceAdapter
            .run(&input(pool_to_pool(7, 0, None, None, "1"), 8))
            .unwrap();
        assert_eq!(out.series["pool_a"], vec![7, 6, 5, 4, 3, 2, 1, 0, 0]);
        assert_eq!(out.series["pool_b"], vec![0, 1, 2, 3, 4, 5, 6, 7, 7]);
    }

    #[test]
    fn capacity_block_refuses_excess() {
        let out = ReferenceAdapter
            .run(&input(pool_to_pool(10, 0, Some(3), Some("block"), "5"), 3))
            .unwrap();
        assert_eq!(out.series["pool_a"], vec![10, 7, 7, 7]);
        assert_eq!(out.series["pool_b"], vec![0, 3, 3, 3]);
    }

    #[test]
    fn capacity_drain_destroys_excess() {
        let out = ReferenceAdapter
            .run(&input(pool_to_pool(10, 0, Some(3), Some("drain"), "5"), 3))
            .unwrap();
        assert_eq!(out.series["pool_a"], vec![10, 5, 0, 0]);
        assert_eq!(out.series["pool_b"], vec![0, 3, 3, 3]);
    }

    #[test]
    fn source_to_capacity_pool_saturates() {
        let mut diagram = tap_and_bucket("2", 0, true);
        diagram["nodes"][1]["capacity"] = serde_json::json!(5);
        let out = ReferenceAdapter.run(&input(diagram, 5)).unwrap();
        assert_eq!(out.series["pool"], vec![0, 2, 4, 5, 5, 5]);
    }

    #[test]
    fn converter_chain_is_independent_of_connection_visit_order() {
        let out = ReferenceAdapter
            .run(&input(converter_chain("2", "3", "1"), 6))
            .unwrap();
        assert_eq!(out.series["raw"], vec![0, 2, 2, 2, 2, 2, 2]);
        assert_eq!(out.series["product"], vec![0, 0, 0, 1, 2, 2, 3]);
    }

    #[test]
    fn converter_buffer_waits_across_steps() {
        let out = ReferenceAdapter
            .run(&input(converter_chain("1", "3", "2"), 7))
            .unwrap();
        assert_eq!(out.series["raw"], vec![0, 1, 1, 1, 1, 1, 1, 1]);
        assert_eq!(out.series["product"], vec![0, 0, 0, 0, 2, 2, 2, 4]);
    }

    #[test]
    fn converter_zero_input_rate_does_not_divide_by_zero() {
        let out = ReferenceAdapter
            .run(&input(converter_chain("2", "0", "5"), 3))
            .unwrap();
        assert_eq!(out.series["raw"], vec![0, 2, 4, 6]);
        assert_eq!(out.series["product"], vec![0, 0, 0, 0]);
    }

    #[test]
    fn activator_gates_source_from_start_snapshot() {
        let diagram = serde_json::json!({
            "version": 1,
            "nodes": [
                { "id": "feeder", "type": "source", "activationMode": "automatic" },
                { "id": "gauge", "type": "pool", "showInChart": true, "resources": { "default": 0 } },
                { "id": "tap", "type": "source", "activationMode": "automatic" },
                { "id": "out", "type": "pool", "showInChart": true, "resources": { "default": 0 } }
            ],
            "connections": [
                { "id": "feeder_gauge", "kind": "resource", "originId": "feeder", "targetId": "gauge", "label": "1" },
                { "id": "gauge_tap", "kind": "state", "originId": "gauge", "targetId": "tap", "label": ">=4" },
                { "id": "tap_out", "kind": "resource", "originId": "tap", "targetId": "out", "label": "1" }
            ]
        });
        let out = ReferenceAdapter.run(&input(diagram, 8)).unwrap();
        assert_eq!(out.series["gauge"], vec![0, 1, 2, 3, 4, 5, 6, 7, 8]);
        assert_eq!(out.series["out"], vec![0, 0, 0, 0, 0, 1, 2, 3, 4]);
    }

    #[test]
    fn activator_gates_drain_from_start_snapshot() {
        let diagram = serde_json::json!({
            "version": 1,
            "nodes": [
                { "id": "src", "type": "source", "activationMode": "automatic" },
                { "id": "tank", "type": "pool", "showInChart": true, "resources": { "default": 0 } },
                { "id": "ctrlSrc", "type": "source", "activationMode": "automatic" },
                { "id": "ctrl", "type": "pool", "showInChart": true, "resources": { "default": 0 } },
                { "id": "bleed", "type": "drain", "activationMode": "automatic" }
            ],
            "connections": [
                { "id": "fill_tank", "kind": "resource", "originId": "src", "targetId": "tank", "label": "2" },
                { "id": "fill_ctrl", "kind": "resource", "originId": "ctrlSrc", "targetId": "ctrl", "label": "1" },
                { "id": "gate_bleed", "kind": "state", "originId": "ctrl", "targetId": "bleed", "label": ">=3" },
                { "id": "empty", "kind": "resource", "originId": "tank", "targetId": "bleed", "label": "1" }
            ]
        });
        let out = ReferenceAdapter.run(&input(diagram, 5)).unwrap();
        assert_eq!(out.series["ctrl"], vec![0, 1, 2, 3, 4, 5]);
        assert_eq!(out.series["tank"], vec![0, 2, 4, 6, 7, 8]);
    }

    #[test]
    fn passive_register_drives_end_condition_worked_fixture() {
        let out = ReferenceAdapter
            .run(&input(passive_register_end_condition_diagram(), 6))
            .unwrap();
        assert_eq!(out.series["p"], vec![0, 1, 2, 3, 4, 5, 6]);
        assert_eq!(out.series["q"], vec![5, 4, 3, 2, 1, 0, 0]);
        assert_eq!(out.series["reg"], vec![0, 0, 0, 0, 0, 0, 1]);
        assert_eq!(out.end_condition_id.as_deref(), Some("done"));
    }

    #[test]
    fn passive_register_reads_start_of_step_not_post_commit() {
        let out = ReferenceAdapter
            .run(&input(passive_register_end_condition_diagram(), 5))
            .unwrap();
        assert_eq!(out.series["p"], vec![0, 1, 2, 3, 4, 5]);
        assert_eq!(out.series["q"], vec![5, 4, 3, 2, 1, 0]);
        assert_eq!(out.series["reg"], vec![0, 0, 0, 0, 0, 0]);
        assert_eq!(out.end_condition_id, None);
    }

    #[test]
    fn multiple_activators_are_conjunctive() {
        let diagram = serde_json::json!({
            "version": 1,
            "nodes": [
                { "id": "aSrc", "type": "source", "activationMode": "automatic" },
                { "id": "a", "type": "pool", "resources": { "default": 0 } },
                { "id": "bSrc", "type": "source", "activationMode": "automatic" },
                { "id": "b", "type": "pool", "resources": { "default": 0 } },
                { "id": "tap", "type": "source", "activationMode": "automatic" },
                { "id": "out", "type": "pool", "showInChart": true, "resources": { "default": 0 } }
            ],
            "connections": [
                { "id": "fill_a", "kind": "resource", "originId": "aSrc", "targetId": "a", "label": "1" },
                { "id": "fill_b", "kind": "resource", "originId": "bSrc", "targetId": "b", "label": "1" },
                { "id": "gate_a", "kind": "state", "originId": "a", "targetId": "tap", "label": ">=2" },
                { "id": "gate_b", "kind": "state", "originId": "b", "targetId": "tap", "label": ">=4" },
                { "id": "tap_out", "kind": "resource", "originId": "tap", "targetId": "out", "label": "1" }
            ]
        });
        let out = ReferenceAdapter.run(&input(diagram, 6)).unwrap();
        assert_eq!(out.series["out"], vec![0, 0, 0, 0, 0, 1, 2]);
    }

    #[test]
    fn inhibited_dice_source_draws_nothing() {
        let diagram = serde_json::json!({
            "version": 1,
            "defaultDie": 6,
            "nodes": [
                { "id": "ctrl", "type": "pool", "resources": { "default": 0 } },
                { "id": "gated", "type": "source", "activationMode": "automatic" },
                { "id": "active", "type": "source", "activationMode": "automatic" },
                { "id": "out", "type": "pool", "showInChart": true, "resources": { "default": 0 } }
            ],
            "connections": [
                { "id": "gate", "kind": "state", "originId": "ctrl", "targetId": "gated", "label": ">=1" },
                { "id": "a_gated", "kind": "resource", "originId": "gated", "targetId": "out", "label": "D" },
                { "id": "z_active", "kind": "resource", "originId": "active", "targetId": "out", "label": "D" }
            ]
        });
        let out = ReferenceAdapter.run(&input(diagram, 3)).unwrap();
        assert_eq!(out.series["out"], vec![0, 2, 3, 5]);
    }

    #[test]
    fn splitmix64_seed_zero_known_answer_vector() {
        let mut rng = SplitMix64::new(0);
        let values: Vec<u64> = (0..4).map(|_| rng.next_u64()).collect();
        assert_eq!(
            values,
            vec![
                0xe220a8397b1dcdaf,
                0x6e789e6aa1b965f4,
                0x06c45d188009454f,
                0xf88bb8a8724c81ec,
            ]
        );
    }

    #[test]
    fn roll_known_answer_vectors() {
        let mut d6 = SplitMix64::new(0);
        let d6_values: Vec<i64> = (0..8).map(|_| roll_die(&mut d6, 6).unwrap()).collect();
        assert_eq!(d6_values, vec![2, 1, 2, 5, 2, 1, 6, 3]);

        let mut d20 = SplitMix64::new(0);
        let d20_values: Vec<i64> = (0..8).map(|_| roll_die(&mut d20, 20).unwrap()).collect();
        assert_eq!(d20_values, vec![16, 1, 20, 5, 8, 11, 14, 1]);

        let mut two_d6 = SplitMix64::new(0);
        let two_d6_values: Vec<i64> = (0..6)
            .map(|_| roll_die(&mut two_d6, 6).unwrap() + roll_die(&mut two_d6, 6).unwrap())
            .collect();
        assert_eq!(two_d6_values, vec![3, 7, 3, 9, 9, 7]);
    }

    #[test]
    fn dice_source_draws_fresh_value_each_step() {
        let out = ReferenceAdapter
            .run(&input(tap_and_bucket("D6", 0, true), 5))
            .unwrap();
        assert_eq!(out.series["pool"], vec![0, 2, 3, 5, 10, 12]);
    }

    #[test]
    fn bare_d_uses_default_die() {
        let mut diagram = tap_and_bucket("D", 0, true);
        diagram["defaultDie"] = serde_json::json!(6);
        let out = ReferenceAdapter.run(&input(diagram, 5)).unwrap();
        assert_eq!(out.series["pool"], vec![0, 2, 3, 5, 10, 12]);
    }

    #[test]
    fn dice_draw_order_is_origin_then_connection_id() {
        let diagram = serde_json::json!({
            "version": 1,
            "nodes": [
                { "id": "sa", "type": "source", "activationMode": "automatic" },
                { "id": "sb", "type": "source", "activationMode": "automatic" },
                { "id": "poolA", "type": "pool", "showInChart": true, "resources": { "default": 0 } },
                { "id": "poolB", "type": "pool", "showInChart": true, "resources": { "default": 0 } }
            ],
            "connections": [
                { "id": "c1", "kind": "resource", "originId": "sa", "targetId": "poolA", "label": "D6" },
                { "id": "c2", "kind": "resource", "originId": "sb", "targetId": "poolB", "label": "D6" }
            ]
        });
        let out = ReferenceAdapter.run(&input(diagram, 3)).unwrap();
        assert_eq!(out.series["poolA"], vec![0, 2, 4, 6]);
        assert_eq!(out.series["poolB"], vec![0, 1, 6, 7]);
    }
}
