//! Subprocess round-trip tests for the `sim-engine-adapter` binary (bead
//! sim-engine-xmm.10).
//!
//! These drive the *built* binary over the real stdin/stdout boundary — exactly
//! how sim-conform invokes it — rather than calling the library. The binary is
//! located via the `CARGO_BIN_EXE_sim-engine-adapter` env var Cargo sets for
//! integration tests.

use std::io::Write;
use std::process::{Command, Stdio};

/// Absolute path to the built adapter binary (set by Cargo for this test).
const ADAPTER: &str = env!("CARGO_BIN_EXE_sim-engine-adapter");

/// The canonical tap & bucket adapter input: `{ diagram, run }`, no `expect`.
const GOLDEN_INPUT: &str = r#"{
  "diagram": {
    "version": 1,
    "name": "tap & bucket",
    "nodes": [
      { "id": "src", "type": "source", "activationMode": "automatic" },
      { "id": "pool", "type": "pool", "showInChart": true, "resources": { "default": 0 } }
    ],
    "connections": [
      { "id": "c1", "kind": "resource", "originId": "src", "targetId": "pool", "label": "1" }
    ]
  },
  "run": { "mode": "quick", "seed": 0, "steps": 5 }
}"#;

const BATHTUB_INPUT: &str = r#"{
  "diagram": {
    "version": 1,
    "name": "bathtub growth",
    "nodes": [
      { "id": "src", "type": "source", "activationMode": "automatic" },
      { "id": "pool", "type": "pool", "showInChart": true, "resources": { "default": 0 } },
      { "id": "drain", "type": "drain", "activationMode": "automatic" }
    ],
    "connections": [
      { "id": "fill", "kind": "resource", "originId": "src", "targetId": "pool", "label": "2" },
      { "id": "empty", "kind": "resource", "originId": "pool", "targetId": "drain", "label": "1" }
    ]
  },
  "run": { "mode": "quick", "seed": 0, "steps": 5 }
}"#;

const END_CONDITION_INPUT: &str = r#"{
  "diagram": {
    "version": 1,
    "nodes": [
      { "id": "srcA", "type": "source", "activationMode": "automatic" },
      { "id": "srcB", "type": "source", "activationMode": "automatic" },
      { "id": "poolA", "type": "pool", "showInChart": true, "resources": { "default": 0 } },
      { "id": "poolB", "type": "pool", "showInChart": true, "resources": { "default": 0 } },
      { "id": "ecA", "type": "endCondition" },
      { "id": "ecB", "type": "endCondition" }
    ],
    "connections": [
      { "id": "fillA", "kind": "resource", "originId": "srcA", "targetId": "poolA", "label": "2" },
      { "id": "fillB", "kind": "resource", "originId": "srcB", "targetId": "poolB", "label": "1" },
      { "id": "stopA", "kind": "state", "originId": "poolA", "targetId": "ecA", "label": ">=5" },
      { "id": "stopB", "kind": "state", "originId": "poolB", "targetId": "ecB", "label": ">=5" }
    ]
  },
  "run": { "mode": "quick", "seed": 0, "steps": 10 }
}"#;

struct AdapterRun {
    stdout: String,
    stderr: String,
    exit_code: Option<i32>,
    success: bool,
}

/// Spawn the adapter, write `stdin`, and capture its output and exit status.
///
/// Writing all of stdin before reading stdout is deadlock-free here because the
/// adapter reads stdin to EOF before writing any stdout (see `src/bin/adapter.rs`),
/// so its stdout pipe never back-pressures while we are still writing. A future
/// adapter that interleaved reads and writes would need a concurrent writer.
fn run_adapter(stdin: &str) -> AdapterRun {
    let mut child = Command::new(ADAPTER)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("failed to spawn sim-engine-adapter");

    // Write all of stdin, then drop the handle so the child sees EOF.
    child
        .stdin
        .take()
        .expect("child stdin")
        .write_all(stdin.as_bytes())
        .expect("failed to write adapter stdin");

    let output = child
        .wait_with_output()
        .expect("failed to wait for adapter");

    AdapterRun {
        stdout: String::from_utf8(output.stdout).expect("adapter stdout is utf8"),
        stderr: String::from_utf8(output.stderr).expect("adapter stderr is utf8"),
        exit_code: output.status.code(),
        success: output.status.success(),
    }
}

fn adapter_input_from_fixture(fixture_json: &str) -> String {
    let fixture: serde_json::Value = serde_json::from_str(fixture_json).unwrap();
    serde_json::to_string(&serde_json::json!({
        "diagram": fixture["diagram"].clone(),
        "run": fixture["run"].clone()
    }))
    .unwrap()
}

fn assert_fixture_round_trips_through_adapter(fixture_json: &str) {
    let fixture: serde_json::Value = serde_json::from_str(fixture_json).unwrap();
    let input = adapter_input_from_fixture(fixture_json);
    let run = run_adapter(&input);

    assert!(run.success, "expected exit 0, got {:?}", run.exit_code);
    assert!(
        run.stderr.is_empty(),
        "success must not write diagnostics, got: {:?}",
        run.stderr
    );

    let value: serde_json::Value =
        serde_json::from_str(&run.stdout).expect("stdout must be valid JSON");
    assert_eq!(value, fixture["expect"]);
}

#[test]
fn golden_round_trip_exits_zero_with_exact_series() {
    let run = run_adapter(GOLDEN_INPUT);

    assert!(run.success, "expected exit 0, got {:?}", run.exit_code);

    let value: serde_json::Value =
        serde_json::from_str(&run.stdout).expect("stdout must be valid JSON");
    assert_eq!(
        value,
        serde_json::json!({ "series": { "pool": [0, 1, 2, 3, 4, 5] } })
    );

    // Key-set is exactly the showInChart nodes: the pool, and not the source.
    let series = value
        .get("series")
        .and_then(|s| s.as_object())
        .expect("series object");
    let keys: Vec<&String> = series.keys().collect();
    assert_eq!(keys, vec!["pool"], "series must key only the charted pool");
}

#[test]
fn engine_of_growth_fixture_round_trips() {
    const FIXTURE: &str = include_str!("../../sim-spec/fixtures/engine-of-growth.json");
    assert_fixture_round_trips_through_adapter(FIXTURE);
}

#[test]
fn node_modifier_fractional_fixture_round_trips() {
    const FIXTURE: &str = include_str!("../../sim-spec/fixtures/node-modifier-fractional.json");
    assert_fixture_round_trips_through_adapter(FIXTURE);
}

#[test]
fn node_modifier_integer_fixture_round_trips() {
    const FIXTURE: &str = include_str!("../../sim-spec/fixtures/node-modifier-integer.json");
    assert_fixture_round_trips_through_adapter(FIXTURE);
}

#[test]
fn forward_trigger_fixture_round_trips() {
    const FIXTURE: &str = include_str!("../../sim-spec/fixtures/trigger-fires-passive-drain.json");
    assert_fixture_round_trips_through_adapter(FIXTURE);
}

#[test]
fn reverse_trigger_fixture_round_trips() {
    const FIXTURE: &str =
        include_str!("../../sim-spec/fixtures/reverse-trigger-on-unsatisfied-pull.json");
    assert_fixture_round_trips_through_adapter(FIXTURE);
}

#[test]
fn passive_register_fixture_round_trips() {
    const FIXTURE: &str =
        include_str!("../../sim-spec/fixtures/passive-register-end-condition.json");
    assert_fixture_round_trips_through_adapter(FIXTURE);
}

#[test]
fn delay_parallel_pipeline_fixture_round_trips() {
    const FIXTURE: &str = include_str!("../../sim-spec/fixtures/delay-parallel-pipeline.json");
    assert_fixture_round_trips_through_adapter(FIXTURE);
}

#[test]
fn non_golden_valid_run_round_trips() {
    // A different steps count (not just the golden 5) -> N+1 entries.
    let input = GOLDEN_INPUT.replace(r#""steps": 5"#, r#""steps": 3"#);
    let run = run_adapter(&input);
    assert!(run.success, "expected exit 0, got {:?}", run.exit_code);
    let value: serde_json::Value = serde_json::from_str(&run.stdout).expect("valid JSON");
    assert_eq!(
        value,
        serde_json::json!({ "series": { "pool": [0, 1, 2, 3] } })
    );
}

#[test]
fn bathtub_run_round_trips() {
    let run = run_adapter(BATHTUB_INPUT);
    assert!(run.success, "expected exit 0, got {:?}", run.exit_code);
    let value: serde_json::Value = serde_json::from_str(&run.stdout).expect("valid JSON");
    assert_eq!(
        value,
        serde_json::json!({ "series": { "pool": [0, 2, 3, 4, 5, 6] } })
    );
}

#[test]
fn end_condition_run_round_trips_with_end_condition_id() {
    let run = run_adapter(END_CONDITION_INPUT);
    assert!(run.success, "expected exit 0, got {:?}", run.exit_code);
    let value: serde_json::Value = serde_json::from_str(&run.stdout).expect("valid JSON");
    assert_eq!(
        value,
        serde_json::json!({
            "series": {
                "poolA": [0, 2, 4, 6],
                "poolB": [0, 1, 2, 3]
            },
            "endConditionId": "ecA"
        })
    );
}

#[test]
fn malformed_json_exits_non_zero_with_empty_stdout() {
    let run = run_adapter("{ this is not json");
    assert!(!run.success, "malformed input must fail");
    assert_eq!(run.exit_code, Some(1));
    assert!(
        run.stdout.is_empty(),
        "stdout must be empty on error, got: {:?}",
        run.stdout
    );
    assert!(!run.stderr.is_empty(), "a diagnostic must go to stderr");
}

#[test]
fn schema_invalid_diagram_exits_non_zero_with_empty_stdout() {
    // Unknown node type -> schema rejection inside load_value.
    let bad = GOLDEN_INPUT.replace(r#""type": "source""#, r#""type": "widget""#);
    let run = run_adapter(&bad);
    assert!(!run.success, "schema-invalid diagram must fail");
    assert_eq!(run.exit_code, Some(1));
    assert!(
        run.stdout.is_empty(),
        "stdout must be empty, got: {:?}",
        run.stdout
    );
    assert!(!run.stderr.is_empty(), "a diagnostic must go to stderr");
}

#[test]
fn non_quick_mode_exits_non_zero_with_empty_stdout() {
    let bad = GOLDEN_INPUT.replace(r#""mode": "quick""#, r#""mode": "animated""#);
    let run = run_adapter(&bad);
    assert!(!run.success);
    assert_eq!(run.exit_code, Some(1));
    assert!(
        run.stdout.is_empty(),
        "stdout must be empty, got: {:?}",
        run.stdout
    );
    assert!(!run.stderr.is_empty(), "a diagnostic must go to stderr");
}

#[test]
fn output_is_seed_independent_at_the_boundary() {
    let seed_0 = run_adapter(GOLDEN_INPUT);
    let other = GOLDEN_INPUT.replace(r#""seed": 0"#, r#""seed": 4242424242"#);
    let seed_big = run_adapter(&other);

    assert!(seed_0.success && seed_big.success);
    assert_eq!(
        seed_0.stdout, seed_big.stdout,
        "fixed-rate stdout must be identical across seeds"
    );
}
