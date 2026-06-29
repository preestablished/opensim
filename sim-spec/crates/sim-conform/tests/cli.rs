//! End-to-end tests that drive the compiled `sim-conform` binary against the
//! committed sample data (sim-spec-huu).
//!
//! `sim-conform` is a binary crate, so these integration tests invoke the built
//! executable (via `CARGO_BIN_EXE_sim-conform`) rather than calling internal
//! modules. They exercise both subcommands on positive and negative inputs.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// Path to the built `sim-conform` binary (provided by Cargo to integration tests).
fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_sim-conform")
}

/// Resolve a path relative to the `sim-spec` repo root (two levels up from the
/// `sim-conform` crate manifest).
fn repo(rel: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(rel)
}

/// The committed golden fixture text, embedded so negative variants can be
/// derived by string mutation.
const GOLDEN: &str = include_str!("../../../fixtures/tap-and-bucket.json");
const MULTIPLE_FIXED: &str = include_str!("../../../fixtures/monte-carlo-fixed-rate.json");

fn run(args: &[&str]) -> Output {
    Command::new(bin())
        .args(args)
        .output()
        .expect("failed to run sim-conform")
}

fn json_files(rel_dir: &str) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(repo(rel_dir))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().map(|e| e == "json").unwrap_or(false))
        .collect();
    files.sort();
    files
}

fn committed_fixtures() -> Vec<PathBuf> {
    let fixtures = json_files("fixtures");
    for required in [
        "bathtub-drain-all.json",
        "bathtub-equilibrium.json",
        "bathtub-growth.json",
        "bathtub-saturation.json",
        "capacity-block.json",
        "capacity-drain.json",
        "delay-parallel-pipeline.json",
        "dice-2d6-source.json",
        "dice-bare-d.json",
        "dice-d6-source.json",
        "dice-draw-order-mixed.json",
        "dice-draw-order-two-pools.json",
        "monte-carlo-d6-source.json",
        "monte-carlo-fixed-rate.json",
        "pool-to-pool-transfer.json",
        "source-capacity-saturation.json",
        "tap-and-bucket.json",
    ] {
        assert!(
            fixtures
                .iter()
                .any(|path| path.file_name().unwrap() == required),
            "missing required fixture {required}"
        );
    }
    fixtures
}

/// Write `text` to a uniquely-named temp file and return its path.
fn temp_fixture(tag: &str, text: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!(
        "sim-conform-huu-{}-{}.json",
        std::process::id(),
        tag
    ));
    std::fs::write(&path, text).expect("write temp fixture");
    path
}

fn stderr(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).to_string()
}

// ============================ validate ============================

#[test]
fn validate_passes_every_committed_fixture() {
    let fixtures = committed_fixtures();
    let fixture_args: Vec<String> = fixtures
        .iter()
        .map(|path| path.to_string_lossy().into_owned())
        .collect();
    let mut args: Vec<&str> = Vec::with_capacity(fixture_args.len() + 1);
    args.push("validate");
    args.extend(fixture_args.iter().map(String::as_str));

    let out = run(&args);
    assert!(out.status.success(), "stderr: {}", stderr(&out));
}

#[test]
fn validate_passes_every_valid_sample() {
    let samples = json_files("schema/tests/valid");
    for path in &samples {
        let out = run(&["validate", path.to_str().unwrap()]);
        assert!(
            out.status.success(),
            "{} should be valid; stderr: {}",
            path.display(),
            stderr(&out)
        );
    }
    assert!(samples.len() >= 8, "expected the full valid sample set");
}

#[test]
fn validate_rejects_every_invalid_sample() {
    let samples = json_files("schema/tests/invalid");
    for path in &samples {
        let out = run(&["validate", path.to_str().unwrap()]);
        assert!(
            !out.status.success(),
            "{} should be rejected but validate passed",
            path.display()
        );
    }
    assert!(samples.len() >= 25, "expected the full invalid sample set");
}

/// Each per-rule negative fixture is SCHEMA-VALID (the diagram is the golden
/// diagram) and violates exactly one self-consistency rule, so validate reaches
/// the rule rather than short-circuiting at schema rejection. We assert the
/// specific rule number appears in the output.
fn assert_rule_violation(tag: &str, fixture: &str, rule_marker: &str) {
    let path = temp_fixture(tag, fixture);
    let out = run(&["validate", path.to_str().unwrap()]);
    assert!(
        !out.status.success(),
        "{tag}: expected failure, stderr: {}",
        stderr(&out)
    );
    assert!(
        stderr(&out).contains(rule_marker),
        "{tag}: expected '{rule_marker}' in output, got: {}",
        stderr(&out)
    );
    let _ = std::fs::remove_file(&path);
}

fn mutate_json(text: &str, f: impl FnOnce(&mut serde_json::Value)) -> String {
    let mut value: serde_json::Value = serde_json::from_str(text).expect("valid fixture JSON");
    f(&mut value);
    serde_json::to_string_pretty(&value).expect("serialize mutated fixture")
}

#[test]
fn validate_rule1_key_set_mismatch() {
    // Charted pool but no expect.series entry for it.
    let f = GOLDEN.replace(
        r#""series": { "pool": [0, 1, 2, 3, 4, 5] }"#,
        r#""series": {}"#,
    );
    assert_rule_violation("rule1", &f, "rule 1");
}

#[test]
fn validate_rule2_wrong_length() {
    let f = GOLDEN.replace("[0, 1, 2, 3, 4, 5]", "[0, 1, 2, 3, 4]");
    assert_rule_violation("rule2", &f, "rule 2");
}

#[test]
fn validate_rule3_wrong_mode() {
    let f = GOLDEN.replace(r#""mode": "quick""#, r#""mode": "animated""#);
    assert_rule_violation("rule3", &f, "rule 3");
}

#[test]
fn validate_rule4_negative_value() {
    let f = GOLDEN.replace("[0, 1, 2, 3, 4, 5]", "[0, 1, 2, 3, 4, -5]");
    assert_rule_violation("rule4", &f, "rule 4");
}

#[test]
fn validate_rule5_wrong_baseline() {
    let f = GOLDEN.replace("[0, 1, 2, 3, 4, 5]", "[9, 1, 2, 3, 4, 5]");
    assert_rule_violation("rule5", &f, "rule 5");
}

#[test]
fn validate_multiple_missing_iterations() {
    let f = mutate_json(MULTIPLE_FIXED, |v| {
        v["run"].as_object_mut().unwrap().remove("iterations");
    });
    assert_rule_violation("multiple-missing-iterations", &f, "iterations is required");
}

#[test]
fn validate_quick_forbids_iterations() {
    let f = mutate_json(GOLDEN, |v| {
        v["run"]["iterations"] = serde_json::json!(4);
    });
    assert_rule_violation("quick-forbids-iterations", &f, "iterations is forbidden");
}

#[test]
fn validate_multiple_requires_batch_not_series() {
    let f = mutate_json(MULTIPLE_FIXED, |v| {
        v["expect"] = serde_json::json!({ "series": { "pool": [0, 2, 4, 6] } });
    });
    assert_rule_violation("multiple-requires-batch", &f, "expect.batch is required");
}

#[test]
fn validate_quick_requires_series_not_batch() {
    let f = mutate_json(GOLDEN, |v| {
        v["expect"] = serde_json::json!({
            "batch": {
                "iterations": 1,
                "series": { "pool": [[0, 1, 2, 3, 4, 5]] },
                "stats": {
                    "pool": {
                        "min": [0, 1, 2, 3, 4, 5],
                        "max": [0, 1, 2, 3, 4, 5],
                        "sum": [0, 1, 2, 3, 4, 5],
                        "mean": [0, 1, 2, 3, 4, 5],
                        "median": [0, 1, 2, 3, 4, 5],
                        "std": [0, 0, 0, 0, 0, 0]
                    }
                }
            }
        });
    });
    assert_rule_violation("quick-requires-series", &f, "expect.series is required");
}

#[test]
fn validate_multiple_rejects_wrong_row_length() {
    let f = mutate_json(MULTIPLE_FIXED, |v| {
        v["expect"]["batch"]["series"]["pool"][0] = serde_json::json!([0, 2, 4]);
    });
    assert_rule_violation("multiple-row-length", &f, "rule 2");
}

#[test]
fn validate_multiple_rejects_wrong_row_count() {
    let f = mutate_json(MULTIPLE_FIXED, |v| {
        v["expect"]["batch"]["series"]["pool"]
            .as_array_mut()
            .unwrap()
            .pop();
    });
    assert_rule_violation("multiple-row-count", &f, "run.iterations");
}

#[test]
fn validate_multiple_rejects_wrong_stats_length() {
    let f = mutate_json(MULTIPLE_FIXED, |v| {
        v["expect"]["batch"]["stats"]["pool"]["sum"] = serde_json::json!([0, 8, 16]);
    });
    assert_rule_violation("multiple-stats-length", &f, "rule 2");
}

// ============================ conform ============================

#[test]
fn conform_passes_every_committed_fixture_with_reference_adapter() {
    let fixtures = committed_fixtures();
    let fixture_args: Vec<String> = fixtures
        .iter()
        .map(|path| path.to_string_lossy().into_owned())
        .collect();
    let mut args: Vec<&str> = Vec::with_capacity(fixture_args.len() + 3);
    args.push("conform");
    args.extend(fixture_args.iter().map(String::as_str));
    args.push("--engine");
    args.push("reference");

    let out = run(&args);
    assert!(out.status.success(), "stderr: {}", stderr(&out));
}

/// Proves the reference adapter does NOT echo `expect`: against a fixture whose
/// expect is wrong at step 5, conform fails AND the diagnostic shows the adapter
/// independently computed 5 (the value derived from the diagram alone).
#[test]
fn conform_detects_mutated_expect_and_proves_independence() {
    let f = GOLDEN.replace("[0, 1, 2, 3, 4, 5]", "[0, 1, 2, 3, 4, 0]");
    let path = temp_fixture("wrong-value", &f);
    let out = run(&["conform", path.to_str().unwrap()]);
    assert!(!out.status.success());
    assert!(
        stderr(&out).contains("adapter 5 != expected 0"),
        "expected adapter's independently-computed 5 in the diagnostic, got: {}",
        stderr(&out)
    );
    let _ = std::fs::remove_file(&path);
}

#[test]
fn conform_detects_mutated_bathtub_expect_and_proves_independence() {
    let f = include_str!("../../../fixtures/bathtub-growth.json")
        .replace("[0, 2, 3, 4, 5, 6]", "[0, 2, 3, 4, 5, 0]");
    let path = temp_fixture("bathtub-wrong-value", &f);
    let out = run(&["conform", path.to_str().unwrap()]);
    assert!(!out.status.success());
    assert!(
        stderr(&out).contains("adapter 6 != expected 0"),
        "expected adapter's independently-computed 6 in the diagnostic, got: {}",
        stderr(&out)
    );
    let _ = std::fs::remove_file(&path);
}

#[test]
fn conform_detects_wrong_series_length() {
    let f = GOLDEN.replace("[0, 1, 2, 3, 4, 5]", "[0, 1, 2, 3, 4]");
    let path = temp_fixture("wrong-length", &f);
    let out = run(&["conform", path.to_str().unwrap()]);
    assert!(!out.status.success());
    assert!(stderr(&out).contains("length"), "stderr: {}", stderr(&out));
    let _ = std::fs::remove_file(&path);
}

#[test]
fn conform_detects_expect_extra_series_key() {
    // expect has a node the adapter does not produce a series for, so the
    // adapter is "missing" it (one key-set-mismatch direction).
    let f = GOLDEN.replace(
        r#""series": { "pool": [0, 1, 2, 3, 4, 5] }"#,
        r#""series": { "pool": [0, 1, 2, 3, 4, 5], "ghost": [0, 0, 0, 0, 0, 0] }"#,
    );
    let path = temp_fixture("expect-extra-key", &f);
    let out = run(&["conform", path.to_str().unwrap()]);
    assert!(!out.status.success());
    assert!(
        stderr(&out).contains("no series for expected node 'ghost'"),
        "expected an adapter-missing-key diagnostic, got: {}",
        stderr(&out)
    );
    let _ = std::fs::remove_file(&path);
}

#[test]
fn conform_detects_adapter_extra_series_key() {
    // expect omits the charted pool, so the adapter's `pool` series is an extra
    // key the expect side does not have (the other key-set-mismatch direction).
    let f = GOLDEN.replace(
        r#""series": { "pool": [0, 1, 2, 3, 4, 5] }"#,
        r#""series": {}"#,
    );
    let path = temp_fixture("adapter-extra-key", &f);
    let out = run(&["conform", path.to_str().unwrap()]);
    assert!(!out.status.success());
    assert!(
        stderr(&out).contains("unexpected series"),
        "expected an adapter-extra-key diagnostic, got: {}",
        stderr(&out)
    );
    let _ = std::fs::remove_file(&path);
}
