//! The run result: per-charted-node value series, and the recorder the step loop
//! uses to build it.
//!
//! [`RunResult`] is what the engine produces and the adapter serializes. Its
//! shape is pinned by `sim-spec/docs/contract-m1.md` §4: an object
//! `{"series": {"<nodeId>": [..]}}` where each value array holds the node's value
//! after each step. Per the step-index convention (§1) the array has `N + 1`
//! entries (index `0` is the pre-execution baseline; indices `1..=N` are the
//! committed values after each executed step). Only `showInChart` nodes are
//! recorded (M1: just the pool).
//!
//! The series map is a [`BTreeMap`] so serialization order is deterministic and
//! reproducible across runs and machines — a requirement for the exact
//! conformance diff.
//!
//! [`RunRecorder`] is the small append-only API the step loop drives: create it
//! with the charted node ids, [`record`](RunRecorder::record) each node's value
//! once per recorded step (baseline first, then after every commit), and
//! [`finish`](RunRecorder::finish) into a [`RunResult`].

use std::collections::BTreeMap;

use serde::Serialize;

/// The result of a run: the recorded value series, keyed by node id.
///
/// Serializes to exactly `{"series": {"<nodeId>": [..]}}` (the M1 adapter output
/// contract). Values are integers (`i64`), non-negative in M1.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RunResult {
    /// node id -> per-step values. Index `0` is the baseline; one entry follows
    /// per executed step, so a series for an `N`-step run has `N + 1` entries.
    series: BTreeMap<String, Vec<i64>>,
    /// The firing endCondition id, present only when the quick run terminated
    /// before the step limit.
    #[serde(rename = "endConditionId", skip_serializing_if = "Option::is_none")]
    end_condition_id: Option<String>,
}

impl RunResult {
    /// The recorded series, keyed by node id (deterministically ordered).
    pub fn series(&self) -> &BTreeMap<String, Vec<i64>> {
        &self.series
    }

    /// The firing endCondition id, if this run terminated early.
    pub fn end_condition_id(&self) -> Option<&str> {
        self.end_condition_id.as_deref()
    }
}

/// Per-step statistics across all iterations for one charted node.
///
/// `std` is the population standard deviation, dividing by `N` iterations (not
/// by `N - 1`).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct StepStats {
    pub min: i64,
    pub max: i64,
    pub sum: i64,
    pub mean: f64,
    pub median: f64,
    pub std: f64,
}

/// Multiple-run result: per-charted-node iteration matrix plus per-step stats.
///
/// The `series` map is the batch matrix: node id -> ordered iteration rows,
/// where each row is the single-run series for that iteration. The `stats` map
/// has one [`StepStats`] value per step index for the same node ids.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct BatchResult {
    iterations: u64,
    series: BTreeMap<String, Vec<Vec<i64>>>,
    stats: BTreeMap<String, Vec<StepStats>>,
}

impl BatchResult {
    /// Build a batch result from an already ordered per-node iteration matrix.
    pub(crate) fn from_matrix(iterations: u64, series: BTreeMap<String, Vec<Vec<i64>>>) -> Self {
        let stats = series
            .iter()
            .map(|(node_id, rows)| (node_id.clone(), stats_for_rows(rows)))
            .collect();

        BatchResult {
            iterations,
            series,
            stats,
        }
    }

    /// Number of iterations represented by this batch.
    pub fn iterations(&self) -> u64 {
        self.iterations
    }

    /// The per-node iteration matrix, keyed deterministically by node id.
    pub fn matrix(&self) -> &BTreeMap<String, Vec<Vec<i64>>> {
        &self.series
    }

    /// Alias for the serialized matrix field.
    pub fn series(&self) -> &BTreeMap<String, Vec<Vec<i64>>> {
        &self.series
    }

    /// Per-step statistics for each charted node.
    pub fn stats(&self) -> &BTreeMap<String, Vec<StepStats>> {
        &self.stats
    }
}

fn stats_for_rows(rows: &[Vec<i64>]) -> Vec<StepStats> {
    let Some(first_row) = rows.first() else {
        return Vec::new();
    };

    (0..first_row.len())
        .map(|step| {
            let values: Vec<i64> = rows.iter().map(|row| row[step]).collect();
            stats_for_values(values)
        })
        .collect()
}

fn stats_for_values(mut values: Vec<i64>) -> StepStats {
    debug_assert!(!values.is_empty());

    let iterations = values.len() as f64;
    let min = values.iter().copied().min().unwrap_or(0);
    let max = values.iter().copied().max().unwrap_or(0);
    let sum = values
        .iter()
        .copied()
        .fold(0i64, |acc, value| acc.saturating_add(value));
    let mean = sum as f64 / iterations;

    values.sort_unstable();
    let median = if values.len() % 2 == 1 {
        values[values.len() / 2] as f64
    } else {
        let right = values.len() / 2;
        (values[right - 1] as f64 + values[right] as f64) / 2.0
    };

    let variance = values
        .iter()
        .map(|value| {
            let delta = *value as f64 - mean;
            delta * delta
        })
        .sum::<f64>()
        / iterations;

    StepStats {
        min,
        max,
        sum,
        mean,
        median,
        std: variance.sqrt(),
    }
}

/// Append-only recorder the step loop uses to build a [`RunResult`].
///
/// Seeded with the charted node ids (one empty series each); the resulting
/// key-set is exactly those ids, matching the conformance contract's
/// key-set-strict rule. [`record`](RunRecorder::record) appends a value to a
/// registered node's series; a call for an *unregistered* id is intentionally a
/// no-op, so the engine may funnel every node through `record` and only the
/// charted ones are kept.
#[derive(Debug, Clone, Default)]
pub struct RunRecorder {
    series: BTreeMap<String, Vec<i64>>,
}

impl RunRecorder {
    /// Create a recorder with one empty series per charted node id. Pass only
    /// `showInChart` nodes (M1: just the pool).
    pub fn new<I, S>(charted_ids: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        RunRecorder {
            series: charted_ids
                .into_iter()
                .map(|id| (id.into(), Vec::new()))
                .collect(),
        }
    }

    /// Append `value` as the next entry in `node_id`'s series.
    ///
    /// Takes a `u64` — the type a node's value has (e.g. `PoolState::value`),
    /// which also encodes the non-negativity the contract requires — so the
    /// engine records `pool.value()` directly with no cast. It is stored as the
    /// `i64` the serialized series uses (matching the frozen adapter-output
    /// shape); the conversion saturates at `i64::MAX`, unreachable for realistic
    /// M1 counts.
    ///
    /// Called once per charted node per recorded step (the baseline at step 0,
    /// then each node's committed value after every executed step). A `node_id`
    /// that was not registered in [`new`](RunRecorder::new) is ignored, which
    /// keeps the key-set exactly the charted set even if the engine iterates all
    /// nodes.
    pub fn record(&mut self, node_id: &str, value: u64) {
        if let Some(series) = self.series.get_mut(node_id) {
            series.push(i64::try_from(value).unwrap_or(i64::MAX));
        }
    }

    /// Consume the recorder, producing the final [`RunResult`].
    pub fn finish(self, end_condition_id: Option<String>) -> RunResult {
        RunResult {
            series: self.series,
            end_condition_id,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn tap_and_bucket_serializes_to_the_contract_output() {
        // The acceptance case: pool = [0,1,2,3,4,5] -> the M1 adapter output.
        let mut rec = RunRecorder::new(["pool"]);
        for v in [0, 1, 2, 3, 4, 5] {
            rec.record("pool", v);
        }
        let result = rec.finish(None);

        // Semantic JSON equality with the contract's output object.
        assert_eq!(
            serde_json::to_value(&result).unwrap(),
            json!({ "series": { "pool": [0, 1, 2, 3, 4, 5] } })
        );
        // ...and the exact compact serialization the adapter writes.
        assert_eq!(
            serde_json::to_string(&result).unwrap(),
            r#"{"series":{"pool":[0,1,2,3,4,5]}}"#
        );
    }

    #[test]
    fn series_accessor_exposes_recorded_values() {
        let mut rec = RunRecorder::new(["pool"]);
        rec.record("pool", 0);
        rec.record("pool", 1);
        let result = rec.finish(None);
        assert_eq!(result.series()["pool"], vec![0, 1]);
    }

    #[test]
    fn recording_an_unregistered_node_is_ignored() {
        // The engine may funnel all nodes through record; only charted (i.e.
        // registered) nodes are kept, so the key-set stays exact.
        let mut rec = RunRecorder::new(["pool"]);
        rec.record("pool", 3);
        rec.record("src", 99); // source is not charted -> ignored
        let result = rec.finish(None);
        assert!(result.series().contains_key("pool"));
        assert!(!result.series().contains_key("src"));
        assert_eq!(result.series().len(), 1);
    }

    #[test]
    fn key_order_is_deterministic() {
        // BTreeMap orders keys lexicographically regardless of insertion order.
        let mut rec = RunRecorder::new(["b", "a", "c"]);
        rec.record("c", 1);
        rec.record("a", 1);
        rec.record("b", 1);
        let result = rec.finish(None);
        let keys: Vec<&String> = result.series().keys().collect();
        assert_eq!(keys, vec!["a", "b", "c"]);
    }

    #[test]
    fn charted_node_with_only_a_baseline_still_appears() {
        // Even one recorded value (the step-0 baseline) yields a present series.
        let mut rec = RunRecorder::new(["pool"]);
        rec.record("pool", 0);
        let result = rec.finish(None);
        assert_eq!(result.series()["pool"], vec![0]);
    }

    #[test]
    fn empty_run_has_no_series() {
        let result = RunRecorder::new(Vec::<String>::new()).finish(None);
        assert_eq!(serde_json::to_string(&result).unwrap(), r#"{"series":{}}"#);
    }

    #[test]
    fn registered_but_never_recorded_node_serializes_as_empty_array() {
        // A charted node that is registered but never recorded keeps its key with
        // an empty series (it would surface downstream as a conform length
        // mismatch, not a silently dropped key).
        let result = RunRecorder::new(["pool"]).finish(None);
        assert_eq!(result.series()["pool"], Vec::<i64>::new());
        assert_eq!(
            serde_json::to_string(&result).unwrap(),
            r#"{"series":{"pool":[]}}"#
        );
    }

    #[test]
    fn two_charted_nodes_grow_independently() {
        // Two pools charted at once: each series accumulates its own values.
        let mut rec = RunRecorder::new(["a", "b"]);
        for (va, vb) in [(0u64, 0u64), (1, 2), (2, 4)] {
            rec.record("a", va);
            rec.record("b", vb);
        }
        let result = rec.finish(None);
        assert_eq!(result.series()["a"], vec![0, 1, 2]);
        assert_eq!(result.series()["b"], vec![0, 2, 4]);
    }

    #[test]
    fn end_condition_id_is_optional_and_serialized_when_present() {
        let result = RunRecorder::new(["pool"]).finish(Some("ecA".to_string()));
        assert_eq!(result.end_condition_id(), Some("ecA"));
        assert_eq!(
            serde_json::to_string(&result).unwrap(),
            r#"{"series":{"pool":[]},"endConditionId":"ecA"}"#
        );
    }
}
