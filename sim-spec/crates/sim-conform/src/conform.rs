//! `conform` subcommand: run fixtures through an engine adapter and diff the
//! actual per-step series or multiple-run batch against the fixture's `expect`.
//!
//! The diff is **key-set-strict**
//! (`docs/contract-m1.md` §5): quick fixtures compare adapter series against
//! `expect.series`; multiple fixtures compare the collected matrix and stats
//! against `expect.batch`. Series plus `min`/`max`/`sum` are exact; `mean`,
//! `median`, and `std` use the documented float tolerance. Any extra/missing
//! nodeId, differing value, or length difference is a conformance failure
//! (non-zero exit).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use serde_json::Value;

use crate::adapter::{Adapter, AdapterInput, SubprocessAdapter};
use crate::adapter_reference::ReferenceAdapter;
use crate::fixture::{Batch, BatchStats, Run};

const FLOAT_STAT_ABS_TOLERANCE: f64 = 1e-9;

/// Run each fixture in `fixtures` through `engine` and diff. Prints per-fixture
/// results and returns a non-zero exit code if any fixture fails to conform (or
/// errors).
pub fn run(fixtures: &[PathBuf], engine: &str) -> ExitCode {
    let adapter = make_adapter(engine);
    let results: Vec<(&Path, Result<Vec<String>, String>)> = fixtures
        .iter()
        .map(|p| (p.as_path(), evaluate_path(p, adapter.as_ref())))
        .collect();
    if report_all(&results) {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

/// Print one report per fixture and return whether **any** fixture failed (a
/// conformance mismatch or an operational error). Pure aggregation seam, kept
/// separate from `ExitCode` so it can be tested directly.
fn report_all(results: &[(&Path, Result<Vec<String>, String>)]) -> bool {
    let mut failed = false;
    for (path, result) in results {
        match result {
            Ok(diffs) if diffs.is_empty() => {
                println!("ok: {} conforms", path.display());
            }
            Ok(diffs) => {
                for d in diffs {
                    eprintln!("mismatch: {d}");
                }
                eprintln!("{}: {} conformance failure(s)", path.display(), diffs.len());
                failed = true;
            }
            Err(e) => {
                eprintln!("error: {}: {e}", path.display());
                failed = true;
            }
        }
    }
    failed
}

/// Resolve the `--engine` value to an adapter: the literal `reference` selects
/// the built-in adapter; anything else is a subprocess command line.
fn make_adapter(engine: &str) -> Box<dyn Adapter> {
    if engine == "reference" {
        Box::new(ReferenceAdapter)
    } else {
        Box::new(SubprocessAdapter::new(engine))
    }
}

fn evaluate_path(path: &Path, adapter: &dyn Adapter) -> Result<Vec<String>, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("cannot read: {e}"))?;
    evaluate(&text, adapter)
}

/// Drive `adapter` with the fixture's diagram+run and diff the result against
/// the fixture's `expect`. `Err` is an operational failure (bad fixture, or the
/// adapter itself errored); `Ok(diffs)` is the conformance result (empty ==
/// conforms).
fn evaluate(text: &str, adapter: &dyn Adapter) -> Result<Vec<String>, String> {
    let value: Value = serde_json::from_str(text).map_err(|e| format!("invalid JSON: {e}"))?;

    let diagram = value
        .get("diagram")
        .ok_or_else(|| "fixture missing 'diagram'".to_string())?
        .clone();
    let run_value = value
        .get("run")
        .cloned()
        .ok_or_else(|| "fixture missing 'run'".to_string())?;
    let run: Run = serde_json::from_value(run_value).map_err(|e| format!("invalid 'run': {e}"))?;

    match run.mode.as_str() {
        "quick" => {
            let expect_series_value = value
                .get("expect")
                .and_then(|e| e.get("series"))
                .cloned()
                .ok_or_else(|| "fixture missing 'expect.series'".to_string())?;
            let expect_series: BTreeMap<String, Vec<Value>> =
                serde_json::from_value(expect_series_value)
                    .map_err(|e| format!("invalid 'expect.series': {e}"))?;
            let expect_end_condition_id = value
                .get("expect")
                .and_then(|e| e.get("endConditionId"))
                .map(|v| {
                    v.as_str().map(str::to_string).ok_or_else(|| {
                        "invalid 'expect.endConditionId': expected string".to_string()
                    })
                })
                .transpose()?;

            // The adapter receives diagram+run verbatim and never `expect`.
            let input = AdapterInput { diagram, run };
            let output = adapter.run(&input).map_err(|e| e.to_string())?;

            let mut diffs = diff_series(&output.series, &expect_series);
            diffs.extend(diff_end_condition_id(
                output.end_condition_id.as_deref(),
                expect_end_condition_id.as_deref(),
            ));
            Ok(diffs)
        }
        "multiple" => {
            let expect_batch_value = value
                .get("expect")
                .and_then(|e| e.get("batch"))
                .cloned()
                .ok_or_else(|| "fixture missing 'expect.batch'".to_string())?;
            let expect_batch: Batch = serde_json::from_value(expect_batch_value)
                .map_err(|e| format!("invalid 'expect.batch': {e}"))?;
            let actual_batch = run_batch(adapter, diagram, &run)?;
            Ok(diff_batch(&actual_batch, &expect_batch))
        }
        other => Err(format!("unsupported run.mode '{other}'")),
    }
}

#[derive(Debug, PartialEq)]
struct ActualBatch {
    iterations: u64,
    series: BTreeMap<String, Vec<Vec<i64>>>,
    stats: BTreeMap<String, ActualBatchStats>,
}

#[derive(Debug, PartialEq)]
struct ActualBatchStats {
    min: Vec<i64>,
    max: Vec<i64>,
    sum: Vec<i64>,
    mean: Vec<f64>,
    median: Vec<f64>,
    std: Vec<f64>,
}

fn run_batch(adapter: &dyn Adapter, diagram: Value, run: &Run) -> Result<ActualBatch, String> {
    let iterations = run
        .iterations
        .ok_or_else(|| "multiple run missing 'iterations'".to_string())?;
    if iterations == 0 {
        return Err("multiple run requires iterations >= 1".to_string());
    }

    let mut batch_series = BTreeMap::<String, Vec<Vec<i64>>>::new();
    let mut seed_gen = SplitMix64::new(run.seed);

    for _ in 0..iterations {
        let seed = seed_gen.next_u64();
        let quick_run = Run {
            mode: "quick".to_string(),
            seed,
            steps: run.steps,
            iterations: None,
        };
        let input = AdapterInput {
            diagram: diagram.clone(),
            run: quick_run,
        };
        let output = adapter.run(&input).map_err(|e| e.to_string())?;
        for (node_id, series) in output.series {
            batch_series.entry(node_id).or_default().push(series);
        }
    }

    let mut stats = BTreeMap::new();
    for (node_id, matrix) in &batch_series {
        let step_count = matrix.first().map(Vec::len).unwrap_or(0);
        let mut min = Vec::with_capacity(step_count);
        let mut max = Vec::with_capacity(step_count);
        let mut sum = Vec::with_capacity(step_count);
        let mut mean = Vec::with_capacity(step_count);
        let mut median = Vec::with_capacity(step_count);
        let mut std = Vec::with_capacity(step_count);

        for t in 0..step_count {
            let mut values: Vec<i64> = matrix
                .iter()
                .filter_map(|row| row.get(t).copied())
                .collect();
            let Some(first) = values.first().copied() else {
                continue;
            };
            let mut step_min = first;
            let mut step_max = first;
            let mut step_sum = 0i64;
            for value in &values {
                let value = *value;
                step_min = step_min.min(value);
                step_max = step_max.max(value);
                step_sum = step_sum.saturating_add(value);
            }
            let n = values.len() as f64;
            let step_mean = step_sum as f64 / n;
            values.sort_unstable();
            let mid = values.len() / 2;
            let step_median = if values.len() % 2 == 1 {
                values[mid] as f64
            } else {
                (values[mid - 1] as f64 + values[mid] as f64) / 2.0
            };
            let variance = values
                .iter()
                .map(|value| {
                    let delta = *value as f64 - step_mean;
                    delta * delta
                })
                .sum::<f64>()
                / n;
            min.push(step_min);
            max.push(step_max);
            sum.push(step_sum);
            mean.push(step_mean);
            median.push(step_median);
            std.push(variance.sqrt());
        }

        stats.insert(
            node_id.clone(),
            ActualBatchStats {
                min,
                max,
                sum,
                mean,
                median,
                std,
            },
        );
    }

    Ok(ActualBatch {
        iterations,
        series: batch_series,
        stats,
    })
}

/// Compute the exact, key-set-strict diff of the adapter's `actual` series
/// against the fixture's `expect`ed series. Returns one message per discrepancy
/// (empty == conforms).
fn diff_series(
    actual: &BTreeMap<String, Vec<i64>>,
    expect: &BTreeMap<String, Vec<Value>>,
) -> Vec<String> {
    let mut out = Vec::new();

    let actual_keys: BTreeSet<&str> = actual.keys().map(String::as_str).collect();
    let expect_keys: BTreeSet<&str> = expect.keys().map(String::as_str).collect();

    for missing in expect_keys.difference(&actual_keys) {
        out.push(format!(
            "adapter produced no series for expected node '{missing}'"
        ));
    }
    for extra in actual_keys.difference(&expect_keys) {
        out.push(format!(
            "adapter produced unexpected series for node '{extra}'"
        ));
    }

    // Compare values only for nodes present on both sides.
    for key in actual_keys.intersection(&expect_keys) {
        let a = &actual[*key];
        let e = &expect[*key];
        if a.len() != e.len() {
            out.push(format!(
                "series '{key}': adapter length {} != expected length {}",
                a.len(),
                e.len()
            ));
            continue;
        }
        for (i, (av, ev)) in a.iter().zip(e.iter()).enumerate() {
            // Bridge i64 (adapter) vs JSON Value (expect) by reading the expect
            // value as an integer. A non-integer expect value (float / out of
            // i64 range / non-number) can never equal an integer output; report
            // it as a malformed expect so the failure points at the fixture, not
            // the adapter. (A fixture that passed `validate` never reaches here
            // malformed.)
            match ev.as_i64() {
                Some(e) if e == *av => {}
                Some(e) => out.push(format!("series '{key}'[{i}]: adapter {av} != expected {e}")),
                None => out.push(format!(
                    "series '{key}'[{i}]: expected value {ev} is not an integer (adapter produced {av})"
                )),
            }
        }
    }

    out
}

fn diff_end_condition_id(actual: Option<&str>, expect: Option<&str>) -> Vec<String> {
    match (actual, expect) {
        (None, None) => Vec::new(),
        (Some(a), Some(e)) if a == e => Vec::new(),
        (Some(a), Some(e)) => vec![format!("endConditionId: adapter '{a}' != expected '{e}'")],
        (Some(a), None) => vec![format!(
            "endConditionId: adapter reported '{a}' but fixture expected no end condition"
        )],
        (None, Some(e)) => vec![format!(
            "endConditionId: adapter reported no end condition but fixture expected '{e}'"
        )],
    }
}

fn diff_batch(actual: &ActualBatch, expect: &Batch) -> Vec<String> {
    let mut out = Vec::new();

    if actual.iterations != expect.iterations {
        out.push(format!(
            "batch iterations: adapter {} != expected {}",
            actual.iterations, expect.iterations
        ));
    }

    out.extend(diff_matrix(&actual.series, &expect.series));
    out.extend(diff_stats(&actual.stats, &expect.stats));
    out
}

fn diff_matrix(
    actual: &BTreeMap<String, Vec<Vec<i64>>>,
    expect: &BTreeMap<String, Vec<Vec<Value>>>,
) -> Vec<String> {
    let mut out = Vec::new();
    let actual_keys: BTreeSet<&str> = actual.keys().map(String::as_str).collect();
    let expect_keys: BTreeSet<&str> = expect.keys().map(String::as_str).collect();

    for missing in expect_keys.difference(&actual_keys) {
        out.push(format!(
            "adapter produced no batch series for expected node '{missing}'"
        ));
    }
    for extra in actual_keys.difference(&expect_keys) {
        out.push(format!(
            "adapter produced unexpected batch series for node '{extra}'"
        ));
    }

    for key in actual_keys.intersection(&expect_keys) {
        let a_rows = &actual[*key];
        let e_rows = &expect[*key];
        if a_rows.len() != e_rows.len() {
            out.push(format!(
                "batch series '{key}': adapter row count {} != expected row count {}",
                a_rows.len(),
                e_rows.len()
            ));
            continue;
        }
        for (row_index, (a, e)) in a_rows.iter().zip(e_rows.iter()).enumerate() {
            out.extend(diff_value_array(
                &format!("batch series '{key}'[{row_index}]"),
                a,
                e,
            ));
        }
    }

    out
}

fn diff_stats(
    actual: &BTreeMap<String, ActualBatchStats>,
    expect: &BTreeMap<String, BatchStats>,
) -> Vec<String> {
    let mut out = Vec::new();
    let actual_keys: BTreeSet<&str> = actual.keys().map(String::as_str).collect();
    let expect_keys: BTreeSet<&str> = expect.keys().map(String::as_str).collect();

    for missing in expect_keys.difference(&actual_keys) {
        out.push(format!(
            "adapter produced no batch stats for expected node '{missing}'"
        ));
    }
    for extra in actual_keys.difference(&expect_keys) {
        out.push(format!(
            "adapter produced unexpected batch stats for node '{extra}'"
        ));
    }

    for key in actual_keys.intersection(&expect_keys) {
        let a = &actual[*key];
        let e = &expect[*key];
        out.extend(diff_value_array(
            &format!("batch stats '{key}.min'"),
            &a.min,
            &e.min,
        ));
        out.extend(diff_value_array(
            &format!("batch stats '{key}.max'"),
            &a.max,
            &e.max,
        ));
        out.extend(diff_value_array(
            &format!("batch stats '{key}.sum'"),
            &a.sum,
            &e.sum,
        ));
        out.extend(diff_float_array(
            &format!("batch stats '{key}.mean'"),
            &a.mean,
            &e.mean,
        ));
        out.extend(diff_float_array(
            &format!("batch stats '{key}.median'"),
            &a.median,
            &e.median,
        ));
        out.extend(diff_float_array(
            &format!("batch stats '{key}.std'"),
            &a.std,
            &e.std,
        ));
    }

    out
}

fn diff_value_array(label: &str, actual: &[i64], expect: &[Value]) -> Vec<String> {
    let mut out = Vec::new();
    if actual.len() != expect.len() {
        out.push(format!(
            "{label}: adapter length {} != expected length {}",
            actual.len(),
            expect.len()
        ));
        return out;
    }
    for (i, (av, ev)) in actual.iter().zip(expect.iter()).enumerate() {
        match ev.as_i64() {
            Some(e) if e == *av => {}
            Some(e) => out.push(format!("{label}[{i}]: adapter {av} != expected {e}")),
            None => out.push(format!(
                "{label}[{i}]: expected value {ev} is not an integer (adapter produced {av})"
            )),
        }
    }
    out
}

fn diff_float_array(label: &str, actual: &[f64], expect: &[Value]) -> Vec<String> {
    let mut out = Vec::new();
    if actual.len() != expect.len() {
        out.push(format!(
            "{label}: adapter length {} != expected length {}",
            actual.len(),
            expect.len()
        ));
        return out;
    }
    for (i, (av, ev)) in actual.iter().zip(expect.iter()).enumerate() {
        match ev.as_f64() {
            Some(e) if e.is_finite() && (*av - e).abs() <= FLOAT_STAT_ABS_TOLERANCE => {}
            Some(e) if e.is_finite() => out.push(format!(
                "{label}[{i}]: adapter {av} != expected {e} within abs tolerance {FLOAT_STAT_ABS_TOLERANCE}"
            )),
            _ => out.push(format!(
                "{label}[{i}]: expected value {ev} is not a finite number (adapter produced {av})"
            )),
        }
    }
    out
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapter::{AdapterError, AdapterOutput};

    const GOLDEN: &str = r#"{
      "name": "tap & bucket",
      "description": "source fills pool",
      "diagram": {
        "version": 1,
        "nodes": [
          { "id": "src", "type": "source", "activationMode": "automatic" },
          { "id": "pool", "type": "pool", "showInChart": true, "resources": { "default": 0 } }
        ],
        "connections": [
          { "id": "c1", "kind": "resource", "originId": "src", "targetId": "pool", "label": "1" }
        ]
      },
      "run": { "mode": "quick", "seed": 0, "steps": 5 },
      "expect": { "series": { "pool": [0, 1, 2, 3, 4, 5] } }
    }"#;

    const MULTIPLE_FIXED: &str = include_str!("../../../fixtures/monte-carlo-fixed-rate.json");

    /// An adapter that returns a fixed, caller-supplied output (a stand-in for a
    /// "wrong engine").
    struct FixedAdapter(AdapterOutput);
    impl Adapter for FixedAdapter {
        fn run(&self, _input: &AdapterInput) -> Result<AdapterOutput, AdapterError> {
            Ok(self.0.clone())
        }
    }

    fn fixed(series: &[(&str, Vec<i64>)]) -> FixedAdapter {
        FixedAdapter(AdapterOutput {
            series: series
                .iter()
                .map(|(k, v)| (k.to_string(), v.clone()))
                .collect(),
            end_condition_id: None,
        })
    }

    #[test]
    fn reference_conforms_to_golden() {
        let diffs = evaluate(GOLDEN, &ReferenceAdapter).unwrap();
        assert!(diffs.is_empty(), "expected conformance, got {diffs:?}");
    }

    #[test]
    fn reference_conforms_to_batch_fixture_with_float_stats() {
        let diffs = evaluate(MULTIPLE_FIXED, &ReferenceAdapter).unwrap();
        assert!(diffs.is_empty(), "expected conformance, got {diffs:?}");
    }

    #[test]
    fn mutated_expect_value_fails() {
        // expect says 99 at step 5; the reference adapter computes 5.
        let bad = GOLDEN.replace("[0, 1, 2, 3, 4, 5]", "[0, 1, 2, 3, 4, 99]");
        let diffs = evaluate(&bad, &ReferenceAdapter).unwrap();
        assert!(diffs.iter().any(|m| m.contains("[5]")), "got {diffs:?}");
    }

    #[test]
    fn wrong_adapter_values_fail() {
        let diffs = evaluate(GOLDEN, &fixed(&[("pool", vec![0, 0, 0, 0, 0, 0])])).unwrap();
        assert!(!diffs.is_empty());
    }

    #[test]
    fn extra_series_key_fails() {
        let adapter = fixed(&[
            ("pool", vec![0, 1, 2, 3, 4, 5]),
            ("ghost", vec![0, 0, 0, 0, 0, 0]),
        ]);
        let diffs = evaluate(GOLDEN, &adapter).unwrap();
        assert!(diffs.iter().any(|m| m.contains("unexpected series")));
    }

    #[test]
    fn missing_series_key_fails() {
        let diffs = evaluate(GOLDEN, &fixed(&[])).unwrap();
        assert!(diffs
            .iter()
            .any(|m| m.contains("no series for expected node")));
    }

    #[test]
    fn wrong_length_fails() {
        let diffs = evaluate(GOLDEN, &fixed(&[("pool", vec![0, 1, 2, 3, 4])])).unwrap();
        assert!(diffs.iter().any(|m| m.contains("length")));
    }

    #[test]
    fn adapter_error_is_operational_error() {
        struct ErrAdapter;
        impl Adapter for ErrAdapter {
            fn run(&self, _: &AdapterInput) -> Result<AdapterOutput, AdapterError> {
                Err(AdapterError::Protocol("boom".to_string()))
            }
        }
        assert!(evaluate(GOLDEN, &ErrAdapter).is_err());
    }

    #[test]
    fn missing_expect_is_error() {
        let no_expect = r#"{ "name": "x", "description": "y",
            "diagram": { "version": 1, "nodes": [], "connections": [] },
            "run": { "mode": "quick", "seed": 0, "steps": 0 } }"#;
        assert!(evaluate(no_expect, &ReferenceAdapter).is_err());
    }

    /// Acceptance: the reference adapter conforms to the committed golden fixture
    /// file on disk.
    #[test]
    fn reference_conforms_to_committed_fixture() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../fixtures/tap-and-bucket.json"
        );
        let diffs = evaluate_path(Path::new(path), &ReferenceAdapter).unwrap();
        assert!(
            diffs.is_empty(),
            "golden fixture must conform, got {diffs:?}"
        );
    }

    #[test]
    fn non_integer_expect_value_reports_as_malformed() {
        // expect contains a float where the adapter produces an integer.
        let bad = GOLDEN.replace("[0, 1, 2, 3, 4, 5]", "[0, 1, 2, 3, 4, 5.5]");
        let diffs = evaluate(&bad, &ReferenceAdapter).unwrap();
        assert!(
            diffs.iter().any(|m| m.contains("is not an integer")),
            "got {diffs:?}"
        );
    }

    #[test]
    fn float_stats_within_tolerance_conform() {
        let fixture = MULTIPLE_FIXED
            .replace(
                r#""mean": [0, 2, 4, 6]"#,
                r#""mean": [0, 2.0000000005, 4, 6]"#,
            )
            .replace(
                r#""median": [0, 2, 4, 6]"#,
                r#""median": [0, 2.0000000005, 4, 6]"#,
            )
            .replace(
                r#""std": [0, 0, 0, 0]"#,
                r#""std": [0, 0.0000000005, 0, 0]"#,
            );
        let diffs = evaluate(&fixture, &ReferenceAdapter).unwrap();
        assert!(diffs.is_empty(), "expected conformance, got {diffs:?}");
    }

    #[test]
    fn float_stats_beyond_tolerance_fail() {
        for (stat, replacement) in [
            ("mean", r#""mean": [0, 2.000000002, 4, 6]"#),
            ("median", r#""median": [0, 2.000000002, 4, 6]"#),
            ("std", r#""std": [0, 0.000000002, 0, 0]"#),
        ] {
            let needle = match stat {
                "mean" => r#""mean": [0, 2, 4, 6]"#,
                "median" => r#""median": [0, 2, 4, 6]"#,
                "std" => r#""std": [0, 0, 0, 0]"#,
                _ => unreachable!(),
            };
            let fixture = MULTIPLE_FIXED.replace(needle, replacement);
            let diffs = evaluate(&fixture, &ReferenceAdapter).unwrap();
            assert!(
                diffs.iter().any(|m| m.contains(&format!(".{stat}'"))),
                "{stat} should fail beyond tolerance, got {diffs:?}"
            );
        }
    }

    #[test]
    fn integer_batch_stats_remain_exact() {
        let bad = MULTIPLE_FIXED.replace(r#""min": [0, 2, 4, 6]"#, r#""min": [0.0, 2, 4, 6]"#);
        let diffs = evaluate(&bad, &ReferenceAdapter).unwrap();
        assert!(
            diffs.iter().any(|m| m.contains("is not an integer")),
            "got {diffs:?}"
        );
    }

    // ---- Exit-code aggregation (report_all) ----

    fn ok_empty() -> Result<Vec<String>, String> {
        Ok(Vec::new())
    }
    fn ok_mismatch() -> Result<Vec<String>, String> {
        Ok(vec!["series 'pool'[1]: adapter 0 != expected 1".to_string()])
    }
    fn op_err() -> Result<Vec<String>, String> {
        Err("cannot read".to_string())
    }

    #[test]
    fn aggregate_all_pass_is_success() {
        let p = Path::new("a.json");
        assert!(!report_all(&[(p, ok_empty()), (p, ok_empty())]));
    }

    #[test]
    fn aggregate_any_mismatch_is_failure() {
        let p = Path::new("a.json");
        assert!(report_all(&[(p, ok_empty()), (p, ok_mismatch())]));
    }

    #[test]
    fn aggregate_operational_error_is_failure() {
        let p = Path::new("a.json");
        assert!(report_all(&[(p, op_err()), (p, ok_empty())]));
    }

    #[test]
    fn aggregate_empty_is_success() {
        assert!(!report_all(&[]));
    }
}
