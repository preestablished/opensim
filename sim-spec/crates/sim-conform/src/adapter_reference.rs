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
//! target pool, and every pull connection reads from the origin pool's
//! start-of-step snapshot. Integer pull labels move `min(r, snapshot)`, and
//! `"all"` moves the full snapshot. Capacity limits clamp accepted inbound;
//! drain overflow destroys excess from a pool-to-pool origin. The connection
//! `label` is a JSON **string** (e.g. `"1"` or `"all"`).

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
    let mut pool_limits: BTreeMap<&str, PoolLimit> = BTreeMap::new();
    for node in &diagram.nodes {
        if let Node::Pool(pool) = node {
            value.insert(node.id(), node.initial_count().unwrap_or(0));
            pool_limits.insert(
                node.id(),
                PoolLimit {
                    capacity: pool.capacity,
                    overflow: OverflowAction::from_option(pool.overflow_action.as_deref()),
                },
            );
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

    // Pre-resolve supported M1 connections once. Validation owns endpoint
    // rejection; the adapter focuses on the behavior it can execute.
    let mut source_pushes: Vec<(&str, i64)> = Vec::new();
    let mut drain_pulls: Vec<(&str, PullRate)> = Vec::new();
    let mut pool_pulls: Vec<(&str, &str, PullRate)> = Vec::new();
    for conn in &diagram.connections {
        let origin = diagram.nodes.iter().find(|n| n.id() == conn.origin_id);
        let target = diagram.nodes.iter().find(|n| n.id() == conn.target_id);

        match (origin, target) {
            (Some(origin), Some(Node::Pool(_))) if is_automatic_source(origin) => {
                source_pushes.push((conn.target_id.as_str(), parse_integer_rate(&conn.label)?));
            }
            (Some(Node::Pool(_)), Some(target)) if is_automatic_drain(target) => {
                drain_pulls.push((conn.origin_id.as_str(), parse_pull_rate(&conn.label)?));
            }
            (Some(Node::Pool(_)), Some(Node::Pool(_))) => {
                pool_pulls.push((
                    conn.origin_id.as_str(),
                    conn.target_id.as_str(),
                    parse_pull_rate(&conn.label)?,
                ));
            }
            _ => {}
        }
    }

    for _step in 0..steps {
        let snapshot = value.clone();
        let mut inbound: BTreeMap<&str, i64> = BTreeMap::new();
        let mut outbound: BTreeMap<&str, i64> = BTreeMap::new();

        for &(target, rate) in &source_pushes {
            if snapshot.contains_key(target) {
                let accepted = accepted_by_target(target, rate, &snapshot, &pool_limits);
                let total = inbound.entry(target).or_default();
                *total = total.saturating_add(accepted);
            }
        }

        for &(origin, rate) in &drain_pulls {
            if let Some(available) = snapshot.get(origin).copied() {
                let pulled = requested_pull(rate, available);
                let total = outbound.entry(origin).or_default();
                *total = total.saturating_add(pulled);
            }
        }

        for &(origin, target, rate) in &pool_pulls {
            let Some(available) = snapshot.get(origin).copied() else {
                continue;
            };
            if !snapshot.contains_key(target) {
                continue;
            }

            let requested = requested_pull(rate, available);
            let accepted = accepted_by_target(target, requested, &snapshot, &pool_limits);
            let origin_loss = match pool_limits.get(target).map(|limit| limit.overflow) {
                Some(OverflowAction::Drain) => requested,
                _ => accepted,
            };

            let outbound_total = outbound.entry(origin).or_default();
            *outbound_total = outbound_total.saturating_add(origin_loss);
            let inbound_total = inbound.entry(target).or_default();
            *inbound_total = inbound_total.saturating_add(accepted);
        }

        for (pool_id, current) in value.iter_mut() {
            let start = snapshot.get(pool_id).copied().unwrap_or(0);
            let next = start
                .saturating_add(inbound.get(pool_id).copied().unwrap_or(0))
                .saturating_sub(outbound.get(pool_id).copied().unwrap_or(0));
            *current = next.max(0);
        }

        for (id, arr) in series.iter_mut() {
            arr.push(*value.get(id.as_str()).unwrap_or(&0));
        }
    }

    Ok(AdapterOutput { series })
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

/// A source fires iff it is automatic. M1 sources require `activationMode:
/// "automatic"`; a source defaults to automatic per `03-nodes.md`, so a missing
/// mode is treated as automatic too.
fn is_automatic_source(node: &Node) -> bool {
    match node {
        Node::Source(s) => matches!(s.activation_mode.as_deref(), None | Some("automatic")),
        Node::Pool(_) | Node::Drain(_) => false,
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
        Node::Source(_) | Node::Pool(_) => false,
    }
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

fn is_canonical_integer_label(label: &str) -> bool {
    match label.as_bytes() {
        b"0" => true,
        [first, rest @ ..] if (b'1'..=b'9').contains(first) => {
            rest.iter().all(|b| b.is_ascii_digit())
        }
        _ => false,
    }
}

/// Parse a drain pull label. `"all"` is distinct from fixed integer flow rates.
fn parse_pull_rate(label: &str) -> Result<PullRate, AdapterError> {
    if label == "all" {
        Ok(PullRate::All)
    } else {
        parse_integer_rate(label).map(PullRate::Fixed)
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
}
