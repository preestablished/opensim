//! The discrete time loop and the M1 two-phase synchronous step model.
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
//! seeded PRNG), so it is reproducible from its seed.
//!
//! - **Step 0** is the initial state: nothing fires; each `showInChart` node's
//!   baseline value is recorded (a pool's initial `resources["default"]`).
//! - **Each executed step `t` in `1..=steps`** runs the two-phase cycle:
//!   *snapshot* the current node values (reads come from this snapshot), resolve
//!   eligibility (automatic sources and drains fire), *stage* each source's
//!   emitted units onto its target pool and each drain pull out of its source
//!   pool (writes are staged, never observed mid-step), *commit* the staged
//!   deltas, then *record* each `showInChart` node's committed value.
//!
//! A recorded series therefore has exactly `steps + 1` entries (indices
//! `0..=steps`). M1 has no randomness, so the output is identical for any
//! `seed`, and all arithmetic is integer.

use std::collections::BTreeMap;

use serde::Deserialize;

use crate::env::SnapshotEnv;
use crate::error::EngineError;
use crate::flow::resolve_flow_rate;
use crate::model::Diagram;
use crate::nodes::NodeState;
use crate::result::{RunRecorder, RunResult};
use crate::rng::SeededRng;
use sim_expression::FlowRate;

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
    /// PRNG seed. Recorded and passed through; M1 has no randomness so it does
    /// not affect the output.
    pub seed: u64,
    /// Number of executed steps `N`; the recorded series has `N + 1` entries.
    pub steps: u64,
}

/// Play a run over a validated diagram, producing its per-charted-node series.
///
/// `diagram` is assumed already validated (e.g. by [`crate::load`]): each
/// connection is either `source -> pool` or `pool -> drain`.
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
    // a freshly seeded PRNG. M1 never draws from the rng, but it is constructed
    // and threaded through so randomness-bearing label forms slot in later.
    let mut node_states: BTreeMap<String, NodeState> = diagram
        .nodes
        .iter()
        .map(|n| (n.id().to_string(), NodeState::from_model(n)))
        .collect();
    let mut rng = SeededRng::new(params.seed);

    // The recorded set is exactly the showInChart nodes (M1: the pool),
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

    // Step 0: baseline, no firing.
    for id in &charted_ids {
        recorder.record(id, charted_value(&node_states, id));
    }

    // Executed steps 1..=steps.
    for _t in 1..=params.steps {
        // Snapshot start-of-step values for the evaluation environment. Reads
        // (flow-rate evaluation) come from this snapshot; staged writes below do
        // not perturb it, so all evaluations within the step see one view.
        let snapshot: BTreeMap<String, u64> = node_states
            .iter()
            .filter_map(|(id, st)| match st {
                NodeState::Pool(p) => Some((id.clone(), p.value())),
                NodeState::Source(_) | NodeState::Drain(_) => None,
            })
            .collect();
        let env = SnapshotEnv::new(&snapshot);

        // Eligibility + stage. Source origins push into pools; pool origins are
        // pull requests from drains and stage outbound on the origin pool. All
        // pull availability is read from `snapshot`, never from staged writes.
        for conn in &diagram.connections {
            let rate = resolve_flow_rate(&conn.label, &env, &mut rng)?;
            match node_states.get(conn.origin_id.as_str()) {
                Some(NodeState::Source(s)) => {
                    let units = match rate {
                        FlowRate::Fixed(rate) => s.emit(u64::try_from(rate).unwrap_or(0)),
                        FlowRate::All => 0,
                        _ => 0,
                    };
                    if let Some(NodeState::Pool(p)) = node_states.get_mut(conn.target_id.as_str()) {
                        p.stage_inbound(units);
                    }
                }
                Some(NodeState::Pool(_)) => {
                    let available = snapshot.get(conn.origin_id.as_str()).copied().unwrap_or(0);
                    let units = match rate {
                        FlowRate::Fixed(rate) => u64::try_from(rate).unwrap_or(0).min(available),
                        FlowRate::All => available,
                        _ => 0,
                    };
                    if let Some(NodeState::Pool(p)) = node_states.get_mut(conn.origin_id.as_str()) {
                        p.stage_outbound(units);
                    }
                }
                // A validated diagram always has source->pool or pool->drain
                // endpoints. Missing/drain origins are reachable only on
                // hand-constructed unvalidated input and stage nothing.
                Some(NodeState::Drain(_)) | None => {}
            }
        }

        // Commit staged deltas into pool state.
        for st in node_states.values_mut() {
            if let NodeState::Pool(p) = st {
                p.commit();
            }
        }

        // Record each charted node's committed value.
        for id in &charted_ids {
            recorder.record(id, charted_value(&node_states, id));
        }
    }

    Ok(recorder.finish())
}

/// The current value of a charted node. Charted nodes are always pools in M1
/// (the schema rejects `showInChart` on a source), so the non-pool arm is
/// unreachable; `0` is a safe non-panicking default.
fn charted_value(states: &BTreeMap<String, NodeState>, id: &str) -> u64 {
    match states.get(id) {
        Some(NodeState::Pool(p)) => p.value(),
        _ => {
            debug_assert!(
                false,
                "charted node {id:?} is not a pool; validated diagrams cannot reach this"
            );
            0
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
            nodes: vec![
                Node::Pool(PoolNode {
                    id: "p".to_string(),
                    label: None,
                    show_in_chart: true,
                    resources: Resources { default: 0 },
                }),
                Node::Pool(PoolNode {
                    id: "p".to_string(),
                    label: None,
                    show_in_chart: true,
                    resources: Resources { default: 5 },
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
}
