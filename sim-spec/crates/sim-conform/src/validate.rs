//! `validate` subcommand: schema validation + fixture self-consistency checks.
//!
//! This is the "no engine wired" mode: it performs **no** behavioral simulation
//! and does **not** diff `expect`. It only proves a fixture (or a bare diagram)
//! is well-formed and internally consistent, exiting non-zero on any violation.
//!
//! Layers, in order:
//! 1. JSON Schema validation of the diagram (`schema` module) — structure,
//!    enums, `additionalProperties: false`, the string flow-rate `label`, and
//!    the `showInChart: true`-on-source/drain rejection.
//! 2. Referential endpoint checks (not expressible in JSON Schema): every
//!    connection is either source-to-pool or pool-to-drain, and `"all"` is valid
//!    only on pool-to-drain connections.
//! 3. Fixture self-consistency rules from `docs/fixture-format.md` (only when the
//!    input is a fixture, not a bare diagram):
//!    1. `expect.series` key-set equals the diagram's `showInChart` nodes exactly;
//!    2. each series length == `run.steps + 1`;
//!    3. `run.mode == "quick"`;
//!    4. every series value is a non-negative integer;
//!    5. `series[node][0]` equals that node's initial held-resource count.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use serde_json::Value;

use crate::fixture::{Diagram, Fixture, Node};
use crate::schema;

/// Validate the fixtures/diagrams at `paths`, printing violations and returning
/// a non-zero exit code if any file has violations or cannot be read.
pub fn run(paths: &[PathBuf]) -> ExitCode {
    let mut any_failed = false;

    for path in paths {
        match validate_path(path) {
            Ok(violations) if violations.is_empty() => {
                println!("ok: {} is valid", path.display());
            }
            Ok(violations) => {
                any_failed = true;
                for v in &violations {
                    eprintln!("violation: {v}");
                }
                eprintln!("{}: {} violation(s)", path.display(), violations.len());
            }
            Err(e) => {
                any_failed = true;
                eprintln!("error: {e}");
            }
        }
    }

    if any_failed {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

/// Read and validate the file at `path`. `Err` is an operational failure (file
/// unreadable); `Ok(violations)` is the validation result (empty == valid).
fn validate_path(path: &Path) -> Result<Vec<String>, String> {
    let text = std::fs::read_to_string(path)
        .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    Ok(validate_str(&text))
}

/// Validate the contents of a fixture-or-diagram JSON document.
pub fn validate_str(text: &str) -> Vec<String> {
    let value: Value = match serde_json::from_str(text) {
        Ok(v) => v,
        Err(e) => return vec![format!("invalid JSON: {e}")],
    };

    // A fixture has a `diagram` key; otherwise treat the document as a bare
    // diagram (schema + referential checks only, no fixture rules).
    if value.get("diagram").is_some() {
        validate_fixture(&value)
    } else {
        validate_bare_diagram(&value)
    }
}

fn validate_bare_diagram(value: &Value) -> Vec<String> {
    let mut violations = schema::validate_diagram(value);
    // Only attempt typed/referential checks once the structure is schema-sound.
    if violations.is_empty() {
        match serde_json::from_value::<Diagram>(value.clone()) {
            Ok(diagram) => violations.extend(referential_violations(&diagram)),
            Err(e) => violations.push(format!("diagram structure: {e}")),
        }
    }
    violations
}

fn validate_fixture(value: &Value) -> Vec<String> {
    // Layer 1: schema-validate the inner diagram.
    let mut violations = match value.get("diagram") {
        Some(diagram) => schema::validate_diagram(diagram),
        None => Vec::new(),
    };

    // Only attempt the typed/referential/rule layers once the diagram is
    // schema-sound (mirrors `validate_bare_diagram`). This avoids double-
    // reporting one defect as both a schema and a structure error, and keeps
    // the typed checks from running on structurally-invalid input.
    if violations.is_empty() {
        match serde_json::from_value::<Fixture>(value.clone()) {
            // Deserializing the wrapper enforces the closed-object rule
            // (deny_unknown_fields) and typed run/expect.
            Ok(fx) => {
                violations.extend(referential_violations(&fx.diagram));
                violations.extend(fixture_rule_violations(&fx));
            }
            Err(e) => violations.push(format!("fixture structure: {e}")),
        }
    }

    violations
}

/// Layer 2: connection endpoints must reference existing nodes of a supported pair.
fn referential_violations(diagram: &Diagram) -> Vec<String> {
    let mut out = Vec::new();
    let mut pool_to_drain_outbound = BTreeMap::<&str, usize>::new();

    for c in &diagram.connections {
        let origin = diagram.nodes.iter().find(|n| n.id() == c.origin_id);
        let target = diagram.nodes.iter().find(|n| n.id() == c.target_id);

        match (origin, target) {
            (None, _) => out.push(format!(
                "connection {}: originId '{}' references no node",
                c.id, c.origin_id
            )),
            (_, None) => out.push(format!(
                "connection {}: targetId '{}' references no node",
                c.id, c.target_id
            )),
            (Some(Node::Source(_)), Some(Node::Pool(_))) => {
                if c.label == "all" {
                    out.push(format!(
                        "connection {}: label \"all\" is only valid for pool-to-drain",
                        c.id
                    ));
                }
            }
            (Some(Node::Pool(_)), Some(Node::Drain(_))) => {
                *pool_to_drain_outbound
                    .entry(c.origin_id.as_str())
                    .or_default() += 1;
            }
            (Some(_), Some(_)) => out.push(format!(
                "connection {}: endpoint pair '{} -> {}' is not supported in M1",
                c.id, c.origin_id, c.target_id
            )),
        }
    }

    for (pool_id, count) in pool_to_drain_outbound {
        if count > 1 {
            out.push(format!(
                "pool '{pool_id}' has {count} outbound pool-to-drain resource connections; at most one is allowed"
            ));
        }
    }

    out
}

/// Layer 3: the five fixture self-consistency rules.
fn fixture_rule_violations(fx: &Fixture) -> Vec<String> {
    let mut out = Vec::new();

    // Rule 3: run.mode == "quick".
    if fx.run.mode != "quick" {
        out.push(format!(
            "rule 3: run.mode must be \"quick\", got \"{}\"",
            fx.run.mode
        ));
    }

    // u64 arithmetic + comparison: a huge `steps` (run is not schema-covered)
    // can never match a real array length, so it yields a rule-2 violation
    // rather than overflowing.
    let expected_len: u64 = fx.run.steps.saturating_add(1);
    let series_keys: BTreeSet<&str> = fx.expect.series.keys().map(String::as_str).collect();
    let chart_keys: BTreeSet<&str> = fx
        .diagram
        .nodes
        .iter()
        .filter(|n| n.show_in_chart())
        .map(Node::id)
        .collect();

    // Rule 1: expect.series key-set equals the diagram's showInChart nodes exactly.
    for missing in chart_keys.difference(&series_keys) {
        out.push(format!(
            "rule 1: node '{missing}' has showInChart:true but no expect.series entry"
        ));
    }
    for extra in series_keys.difference(&chart_keys) {
        let why = match fx.diagram.nodes.iter().find(|n| n.id() == *extra) {
            None => "references no node".to_string(),
            Some(_) => "references a node that is not showInChart:true".to_string(),
        };
        out.push(format!("rule 1: expect.series key '{extra}' {why}"));
    }

    for (node_id, arr) in &fx.expect.series {
        // Rule 2: each series length == run.steps + 1.
        if arr.len() as u64 != expected_len {
            out.push(format!(
                "rule 2: series '{node_id}' has {} entries, expected run.steps+1 = {expected_len}",
                arr.len()
            ));
        }

        // Rule 4: every series value is a non-negative integer.
        for (i, v) in arr.iter().enumerate() {
            if !is_non_negative_integer(v) {
                out.push(format!(
                    "rule 4: series '{node_id}'[{i}] = {v} is not a non-negative integer"
                ));
            }
        }

        // Rule 5: series[node][0] equals that node's initial held-resource count.
        // Only compares when series[0] is a valid non-negative integer (so a
        // rule-4 failure isn't double-reported here). i128 comparison spans the
        // full u64 baseline range without the as_i64 truncation skip.
        if let Some(node) = fx.diagram.nodes.iter().find(|n| n.id() == node_id) {
            if let Some(initial) = node.initial_count() {
                if let Some(first) = arr.first().and_then(Value::as_u64) {
                    if i128::from(first) != i128::from(initial) {
                        out.push(format!(
                            "rule 5: series '{node_id}'[0] = {first} != initial held count {initial}"
                        ));
                    }
                }
            }
        }
    }

    out
}

/// A JSON value is a non-negative integer iff it is an integer number with no
/// fractional part and value >= 0. (`as_u64` rejects negatives, fractions, and
/// non-numbers; booleans are not JSON numbers.)
fn is_non_negative_integer(v: &Value) -> bool {
    v.as_u64().is_some()
}

#[cfg(test)]
mod tests {
    use super::validate_str;

    /// The canonical golden fixture, inlined so the test is self-contained.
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

    fn assert_valid(text: &str) {
        let v = validate_str(text);
        assert!(v.is_empty(), "expected valid, got violations: {v:?}");
    }

    fn assert_violates(text: &str, needle: &str) {
        let v = validate_str(text);
        assert!(
            v.iter().any(|m| m.contains(needle)),
            "expected a violation containing {needle:?}, got: {v:?}"
        );
    }

    #[test]
    fn golden_fixture_is_valid() {
        assert_valid(GOLDEN);
    }

    #[test]
    fn invalid_json_reported() {
        assert_violates("{ not json", "invalid JSON");
    }

    // ---- Schema rejections (layer 1) ----

    #[test]
    fn schema_rejects_unknown_node_type() {
        let f = GOLDEN.replace(r#""type": "source""#, r#""type": "widget""#);
        assert_violates(&f, "schema");
    }

    #[test]
    fn schema_rejects_fractional_resources() {
        let f = GOLDEN.replace(r#""default": 0 }"#, r#""default": 1.5 }"#);
        assert_violates(&f, "schema");
    }

    #[test]
    fn schema_rejects_label_as_number() {
        let f = GOLDEN.replace(r#""label": "1""#, r#""label": 1"#);
        assert_violates(&f, "schema");
    }

    #[test]
    fn schema_rejects_leading_zero_label() {
        let f = GOLDEN.replace(r#""label": "1""#, r#""label": "01""#);
        assert_violates(&f, "schema");
    }

    #[test]
    fn schema_rejects_show_in_chart_on_source() {
        let f = GOLDEN.replace(
            r#"{ "id": "src", "type": "source", "activationMode": "automatic" }"#,
            r#"{ "id": "src", "type": "source", "activationMode": "automatic", "showInChart": true }"#,
        );
        assert_violates(&f, "schema");
    }

    // ---- Referential checks (layer 2) ----

    #[test]
    fn referential_origin_must_be_source() {
        // Point originId at the pool (a non-source).
        let f = GOLDEN.replace(r#""originId": "src""#, r#""originId": "pool""#);
        assert_violates(&f, "not supported in M1");
    }

    #[test]
    fn referential_dangling_target() {
        let f = GOLDEN.replace(r#""targetId": "pool""#, r#""targetId": "ghost""#);
        assert_violates(&f, "references no node");
    }

    // ---- Fixture self-consistency rules (layer 3) ----

    #[test]
    fn rule1_extra_series_key() {
        let f = GOLDEN.replace(
            r#""series": { "pool": [0, 1, 2, 3, 4, 5] }"#,
            r#""series": { "pool": [0, 1, 2, 3, 4, 5], "src": [0, 0, 0, 0, 0, 0] }"#,
        );
        assert_violates(&f, "rule 1");
    }

    #[test]
    fn rule1_missing_series_for_charted_node() {
        let f = GOLDEN.replace(
            r#""series": { "pool": [0, 1, 2, 3, 4, 5] }"#,
            r#""series": {}"#,
        );
        assert_violates(&f, "rule 1");
    }

    #[test]
    fn rule2_wrong_length() {
        let f = GOLDEN.replace("[0, 1, 2, 3, 4, 5]", "[0, 1, 2, 3, 4]");
        assert_violates(&f, "rule 2");
    }

    #[test]
    fn rule3_wrong_mode() {
        let f = GOLDEN.replace(r#""mode": "quick""#, r#""mode": "animated""#);
        assert_violates(&f, "rule 3");
    }

    #[test]
    fn rule4_negative_series_value() {
        let f = GOLDEN.replace("[0, 1, 2, 3, 4, 5]", "[0, 1, 2, 3, 4, -5]");
        assert_violates(&f, "rule 4");
    }

    #[test]
    fn rule4_fractional_series_value() {
        let f = GOLDEN.replace("[0, 1, 2, 3, 4, 5]", "[0, 1, 2, 3, 4, 5.5]");
        assert_violates(&f, "rule 4");
    }

    #[test]
    fn rule5_wrong_baseline() {
        // Pool starts at 0, but claim the baseline is 9.
        let f = GOLDEN.replace("[0, 1, 2, 3, 4, 5]", "[9, 1, 2, 3, 4, 5]");
        assert_violates(&f, "rule 5");
    }

    #[test]
    fn closed_object_unknown_top_level_key() {
        let f = GOLDEN.replace(
            r#""name": "tap & bucket","#,
            r#""name": "tap & bucket", "notes": "stray","#,
        );
        assert_violates(&f, "fixture structure");
    }

    #[test]
    fn rule2_too_long() {
        let f = GOLDEN.replace("[0, 1, 2, 3, 4, 5]", "[0, 1, 2, 3, 4, 5, 6]");
        assert_violates(&f, "rule 2");
    }

    #[test]
    fn rule4_float_with_zero_fraction() {
        // 2.0 is a JSON float, not an integer token — must be rejected.
        let f = GOLDEN.replace("[0, 1, 2, 3, 4, 5]", "[0, 1, 2.0, 3, 4, 5]");
        assert_violates(&f, "rule 4");
    }

    #[test]
    fn rule4_boolean_series_value() {
        let f = GOLDEN.replace("[0, 1, 2, 3, 4, 5]", "[0, 1, true, 3, 4, 5]");
        assert_violates(&f, "rule 4");
    }

    #[test]
    fn rule4_string_series_value() {
        let f = GOLDEN.replace("[0, 1, 2, 3, 4, 5]", r#"[0, 1, "5", 3, 4, 5]"#);
        assert_violates(&f, "rule 4");
    }

    #[test]
    fn rule4_null_series_value() {
        let f = GOLDEN.replace("[0, 1, 2, 3, 4, 5]", "[0, 1, null, 3, 4, 5]");
        assert_violates(&f, "rule 4");
    }

    #[test]
    fn behaviorally_wrong_but_wellformed_passes() {
        // Wrong step-5 value (should be 5), but right length, baseline, and
        // integer-ness. `validate` does NOT simulate, so this MUST pass — the
        // behavioral check is `conform`'s job.
        let f = GOLDEN.replace("[0, 1, 2, 3, 4, 5]", "[0, 1, 2, 3, 4, 99]");
        assert_valid(&f);
    }

    #[test]
    fn referential_target_must_be_pool() {
        // Point targetId at the source (a non-pool).
        let f = GOLDEN.replace(r#""targetId": "pool""#, r#""targetId": "src""#);
        assert_violates(&f, "not supported in M1");
    }

    #[test]
    fn referential_dangling_origin() {
        let f = GOLDEN.replace(r#""originId": "src""#, r#""originId": "ghost""#);
        assert_violates(&f, "references no node");
    }

    // ---- Bare diagram (no fixture rules) ----

    #[test]
    fn bare_valid_diagram() {
        let diagram = r#"{
          "version": 1,
          "nodes": [
            { "id": "src", "type": "source", "activationMode": "automatic" },
            { "id": "pool", "type": "pool", "showInChart": true, "resources": { "default": 0 } }
          ],
          "connections": [
            { "id": "c1", "kind": "resource", "originId": "src", "targetId": "pool", "label": "2" }
          ]
        }"#;
        assert_valid(diagram);
    }

    #[test]
    fn bare_valid_bathtub_diagram() {
        let diagram = r#"{
          "version": 1,
          "nodes": [
            { "id": "src", "type": "source", "activationMode": "automatic" },
            { "id": "pool", "type": "pool", "showInChart": true, "resources": { "default": 3 } },
            { "id": "drain", "type": "drain", "activationMode": "automatic" }
          ],
          "connections": [
            { "id": "fill", "kind": "resource", "originId": "src", "targetId": "pool", "label": "2" },
            { "id": "empty", "kind": "resource", "originId": "pool", "targetId": "drain", "label": "all" }
          ]
        }"#;
        assert_valid(diagram);
    }

    #[test]
    fn bare_diagram_referential_error() {
        // Schema-valid structure, but originId points at the pool (not a source).
        let diagram = r#"{
          "version": 1,
          "nodes": [
            { "id": "src", "type": "source", "activationMode": "automatic" },
            { "id": "pool", "type": "pool", "showInChart": true, "resources": { "default": 0 } }
          ],
          "connections": [
            { "id": "c1", "kind": "resource", "originId": "pool", "targetId": "pool", "label": "1" }
          ]
        }"#;
        assert_violates(diagram, "not supported in M1");
    }

    #[test]
    fn source_to_pool_all_is_invalid() {
        let diagram = r#"{
          "version": 1,
          "nodes": [
            { "id": "src", "type": "source", "activationMode": "automatic" },
            { "id": "pool", "type": "pool", "showInChart": true, "resources": { "default": 0 } }
          ],
          "connections": [
            { "id": "fill", "kind": "resource", "originId": "src", "targetId": "pool", "label": "all" }
          ]
        }"#;
        assert_violates(diagram, "only valid for pool-to-drain");
    }

    #[test]
    fn drain_outbound_connection_is_invalid() {
        let diagram = r#"{
          "version": 1,
          "nodes": [
            { "id": "pool", "type": "pool", "showInChart": true, "resources": { "default": 3 } },
            { "id": "drain", "type": "drain", "activationMode": "automatic" }
          ],
          "connections": [
            { "id": "bad", "kind": "resource", "originId": "drain", "targetId": "pool", "label": "1" }
          ]
        }"#;
        assert_violates(diagram, "not supported in M1");
    }

    #[test]
    fn drain_to_drain_connection_is_invalid() {
        let diagram = r#"{
          "version": 1,
          "nodes": [
            { "id": "drain_a", "type": "drain", "activationMode": "automatic" },
            { "id": "drain_b", "type": "drain", "activationMode": "automatic" }
          ],
          "connections": [
            { "id": "bad", "kind": "resource", "originId": "drain_a", "targetId": "drain_b", "label": "1" }
          ]
        }"#;
        assert_violates(diagram, "not supported in M1");
    }

    #[test]
    fn source_to_drain_connection_is_invalid() {
        let diagram = r#"{
          "version": 1,
          "nodes": [
            { "id": "src", "type": "source", "activationMode": "automatic" },
            { "id": "drain", "type": "drain", "activationMode": "automatic" }
          ],
          "connections": [
            { "id": "bad", "kind": "resource", "originId": "src", "targetId": "drain", "label": "1" }
          ]
        }"#;
        assert_violates(diagram, "not supported in M1");
    }

    #[test]
    fn drain_with_resources_is_schema_invalid() {
        let diagram = r#"{
          "version": 1,
          "nodes": [
            {
              "id": "drain",
              "type": "drain",
              "activationMode": "automatic",
              "resources": { "default": 0 }
            }
          ],
          "connections": []
        }"#;
        assert_violates(diagram, "schema");
    }

    #[test]
    fn drain_show_in_chart_true_is_schema_invalid() {
        let diagram = r#"{
          "version": 1,
          "nodes": [
            {
              "id": "drain",
              "type": "drain",
              "activationMode": "automatic",
              "showInChart": true
            }
          ],
          "connections": []
        }"#;
        assert_violates(diagram, "schema");
    }

    #[test]
    fn at_most_one_pool_to_drain_connection_per_pool() {
        let diagram = r#"{
          "version": 1,
          "nodes": [
            { "id": "pool", "type": "pool", "showInChart": true, "resources": { "default": 3 } },
            { "id": "drain_a", "type": "drain", "activationMode": "automatic" },
            { "id": "drain_b", "type": "drain", "activationMode": "automatic" }
          ],
          "connections": [
            { "id": "empty_a", "kind": "resource", "originId": "pool", "targetId": "drain_a", "label": "1" },
            { "id": "empty_b", "kind": "resource", "originId": "pool", "targetId": "drain_b", "label": "1" }
          ]
        }"#;
        assert_violates(diagram, "at most one");
    }
}
