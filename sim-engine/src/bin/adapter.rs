//! `sim-engine-adapter` — the conformance adapter binary.
//!
//! sim-spec's `sim-conform` runner drives an engine over a frozen subprocess
//! JSON boundary (`sim-spec/docs/contract-m1.md` §4): it writes
//! `{ "diagram": <diagram>, "run": <RunParams> }` to the adapter's stdin and
//! reads `{ "series": { "<nodeId>": number[] } }` from its stdout. The adapter
//! never receives `expect`.
//!
//! This binary is deliberately thin: all simulation logic lives in the
//! `sim_engine` library. It reads stdin, validates+loads the diagram
//! ([`sim_engine::load_value`]), runs it ([`sim_engine::run`]), and serializes
//! the [`sim_engine::RunResult`] to stdout.
//!
//! Exit convention: `0` and the series JSON on stdout for a well-formed run; on
//! any error (unreadable/invalid input, validation failure, engine error) it
//! writes a diagnostic to **stderr**, leaves **stdout empty**, and exits
//! non-zero — so the runner surfaces it as a conformance failure. Nothing but
//! the result object is ever written to stdout (`sim-conform`'s `AdapterOutput`
//! is `deny_unknown_fields`, so a stray field or log line would break its parse).

use std::io::{self, Read};

use serde::Deserialize;
use sim_engine::{load_value, run, RunParams};

/// The adapter input envelope: the fixture's `diagram` and `run` blocks,
/// verbatim. `diagram` is kept as a raw value and validated by
/// [`load_value`]; `run` is the typed [`RunParams`] (itself
/// `deny_unknown_fields`). The envelope is lenient about extra top-level keys so
/// the adapter is robust to additive changes on the runner side.
#[derive(Deserialize)]
struct AdapterInput {
    diagram: serde_json::Value,
    run: RunParams,
}

/// Parse one adapter-input JSON document, run it, and return the series JSON to
/// write to stdout. Every failure is an `Err(String)` diagnostic for stderr; the
/// caller writes it there and exits non-zero without touching stdout.
fn process(input: &str) -> Result<String, String> {
    let envelope: AdapterInput =
        serde_json::from_str(input).map_err(|e| format!("invalid adapter input JSON: {e}"))?;

    // load_value runs schema validation + typed deserialization + referential
    // checks; run() executes the two-phase step loop. Both surface as EngineError.
    let diagram = load_value(envelope.diagram).map_err(|e| e.to_string())?;
    let result = run(&diagram, envelope.run).map_err(|e| e.to_string())?;

    serde_json::to_string(&result).map_err(|e| format!("failed to serialize result: {e}"))
}

fn main() {
    let mut input = String::new();
    if let Err(e) = io::stdin().read_to_string(&mut input) {
        eprintln!("sim-engine-adapter: failed to read stdin: {e}");
        std::process::exit(1);
    }

    match process(&input) {
        Ok(series_json) => println!("{series_json}"),
        Err(diagnostic) => {
            eprintln!("sim-engine-adapter: {diagnostic}");
            std::process::exit(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::process;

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

    #[test]
    fn golden_input_produces_the_contract_output() {
        assert_eq!(
            process(GOLDEN_INPUT).unwrap(),
            r#"{"series":{"pool":[0,1,2,3,4,5]}}"#
        );
    }

    #[test]
    fn seed_does_not_change_the_output() {
        let other = GOLDEN_INPUT.replace(r#""seed": 0"#, r#""seed": 987654321"#);
        assert_eq!(process(&other).unwrap(), process(GOLDEN_INPUT).unwrap());
    }

    #[test]
    fn bathtub_input_produces_the_contract_output() {
        assert_eq!(
            process(BATHTUB_INPUT).unwrap(),
            r#"{"series":{"pool":[0,2,3,4,5,6]}}"#
        );
    }

    #[test]
    fn end_condition_input_emits_truncated_series_and_id() {
        assert_eq!(
            process(END_CONDITION_INPUT).unwrap(),
            r#"{"series":{"poolA":[0,2,4,6],"poolB":[0,1,2,3]},"endConditionId":"ecA"}"#
        );
    }

    #[test]
    fn invalid_json_is_an_error() {
        assert!(process("{ not json").is_err());
    }

    #[test]
    fn empty_and_whitespace_input_are_errors() {
        assert!(process("").is_err());
        assert!(process("   \n\t ").is_err());
    }

    #[test]
    fn missing_diagram_is_an_error() {
        let no_diagram = r#"{ "run": { "mode": "quick", "seed": 0, "steps": 5 } }"#;
        assert!(process(no_diagram).is_err());
    }

    #[test]
    fn an_unexpected_expect_field_is_ignored() {
        // The adapter never receives `expect`, but the envelope is lenient: a
        // stray `expect` (or any extra top-level key) is ignored, not an error.
        let with_expect = GOLDEN_INPUT.replace(
            r#""run": { "mode": "quick", "seed": 0, "steps": 5 }"#,
            r#""run": { "mode": "quick", "seed": 0, "steps": 5 }, "expect": { "series": { "pool": [0,1,2,3,4,5] } }"#,
        );
        assert_eq!(
            process(&with_expect).unwrap(),
            r#"{"series":{"pool":[0,1,2,3,4,5]}}"#
        );
    }

    #[test]
    fn missing_run_block_is_an_error() {
        let no_run = r#"{ "diagram": { "version": 1, "nodes": [], "connections": [] } }"#;
        assert!(process(no_run).is_err());
    }

    #[test]
    fn non_quick_mode_is_an_error() {
        let bad = GOLDEN_INPUT.replace(r#""mode": "quick""#, r#""mode": "animated""#);
        assert!(process(&bad).is_err());
    }

    #[test]
    fn malformed_diagram_is_an_error() {
        // Unknown node type -> schema rejection inside load_value.
        let bad = GOLDEN_INPUT.replace(r#""type": "source""#, r#""type": "widget""#);
        assert!(process(&bad).is_err());
    }

    #[test]
    fn unresolvable_label_is_an_error() {
        // Bare dice need diagram.defaultDie.
        let bad = GOLDEN_INPUT.replace(r#""label": "1""#, r#""label": "D""#);
        assert!(process(&bad).is_err());
    }

    #[test]
    fn extra_field_in_run_block_is_an_error() {
        // RunParams is deny_unknown_fields.
        let bad = GOLDEN_INPUT.replace(
            r#""run": { "mode": "quick", "seed": 0, "steps": 5 }"#,
            r#""run": { "mode": "quick", "seed": 0, "steps": 5, "extra": true }"#,
        );
        assert!(process(&bad).is_err());
    }
}
