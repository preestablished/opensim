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
//! target pool, and each pool's value becomes its previous value plus the net
//! inbound this step (no capacity limit). The connection `label` is a JSON
//! **string** (e.g. `"1"`) parsed to obtain `r`.

// Constructed by `conform` (sim-spec-kkq) for `--engine reference`; until then it
// is only exercised by tests.
#![allow(dead_code)]

use std::collections::BTreeMap;

use crate::adapter::{Adapter, AdapterError, AdapterInput, AdapterOutput};
use crate::fixture::{Diagram, Node};

/// The built-in reference adapter.
pub struct ReferenceAdapter;

impl Adapter for ReferenceAdapter {
    fn run(&self, input: &AdapterInput) -> Result<AdapterOutput, AdapterError> {
        let diagram: Diagram = serde_json::from_value(input.diagram.clone()).map_err(|e| {
            AdapterError::Protocol(format!("reference adapter: cannot read diagram: {e}"))
        })?;
        simulate(&diagram, input.run.steps)
    }
}

/// Apply the M1 step semantic to `diagram` for `steps` executed steps, returning
/// the per-step series for exactly the `showInChart` nodes.
fn simulate(diagram: &Diagram, steps: u64) -> Result<AdapterOutput, AdapterError> {
    // Current held value of every pool (charted or not), id -> value.
    let mut value: BTreeMap<&str, i64> = BTreeMap::new();
    for node in &diagram.nodes {
        if let Node::Pool(_) = node {
            value.insert(node.id(), node.initial_count().unwrap_or(0));
        }
    }

    // Series for exactly the charted nodes, seeded with the step-0 baseline.
    let mut series: BTreeMap<String, Vec<i64>> = BTreeMap::new();
    for node in &diagram.nodes {
        if node.show_in_chart() {
            let baseline = *value.get(node.id()).unwrap_or(&0);
            series.insert(node.id().to_string(), vec![baseline]);
        }
    }

    // Pre-resolve each connection's (target, rate) once: a firing source emits
    // `r` into its target every step, and M1 sources never deplete.
    let mut inflows: Vec<(&str, i64)> = Vec::new();
    for conn in &diagram.connections {
        let origin_fires = diagram
            .nodes
            .iter()
            .any(|n| n.id() == conn.origin_id && is_automatic_source(n));
        if origin_fires {
            inflows.push((conn.target_id.as_str(), parse_rate(&conn.label)?));
        }
    }

    for _step in 0..steps {
        // M1 sources have unlimited supply and do not read pool state, so each
        // step's net inbound per pool is constant (the pre-resolved `inflows`).
        // Applying it directly is equivalent to the §2 snapshot-then-commit step
        // for this source->pool topology (no depletion, no capacity, no rate
        // modifiers in M1).
        for &(target, rate) in &inflows {
            if let Some(v) = value.get_mut(target) {
                *v = v.saturating_add(rate);
            }
        }
        for (id, arr) in series.iter_mut() {
            arr.push(*value.get(id.as_str()).unwrap_or(&0));
        }
    }

    Ok(AdapterOutput { series })
}

/// A source fires iff it is automatic. M1 sources require `activationMode:
/// "automatic"`; a source defaults to automatic per `03-nodes.md`, so a missing
/// mode is treated as automatic too.
fn is_automatic_source(node: &Node) -> bool {
    match node {
        Node::Source(s) => matches!(s.activation_mode.as_deref(), None | Some("automatic")),
        Node::Pool(_) | Node::Drain(_) => false,
    }
}

/// Parse a flow-rate label (a JSON string like `"1"`) into its non-negative
/// integer rate. The adapter does not assume the diagram was validated, so a
/// non-integer or negative label is rejected here rather than silently producing
/// a wrong (e.g. decreasing) series.
fn parse_rate(label: &str) -> Result<i64, AdapterError> {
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
            Err(AdapterError::Protocol(m)) => assert!(m.contains("negative")),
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
}
