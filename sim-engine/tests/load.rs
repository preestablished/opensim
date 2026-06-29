//! Acceptance tests for `sim_engine::load` (bead sim-engine-xmm.2).
//!
//! The canonical tap & bucket diagram must load; the rejection cases enumerated
//! in the bead must each fail. Tests mutate the golden diagram with string
//! replacement so each case differs from the accepted baseline by exactly the
//! property under test.

// Use the crate's curated re-exports (sim_engine::{EngineError, load, load_value})
// rather than the module paths, so the tests also exercise the public surface.
use sim_engine::{load, load_value, EngineError};

/// The canonical tap & bucket *diagram* object from
/// `sim-spec/docs/contract-m1.md` (the diagram only — `load` takes the diagram,
/// not the `{ diagram, run }` adapter envelope).
const GOLDEN: &str = r#"{
  "version": 1,
  "name": "tap & bucket",
  "nodes": [
    { "id": "src", "type": "source", "label": "Tap", "activationMode": "automatic" },
    { "id": "pool", "type": "pool", "label": "Bucket", "showInChart": true, "resources": { "default": 0 } }
  ],
  "connections": [
    { "id": "c1", "kind": "resource", "originId": "src", "targetId": "pool", "label": "1" }
  ]
}"#;

fn assert_rejected(json: &str) -> EngineError {
    match load(json) {
        Ok(_) => panic!("expected load to reject the diagram, but it succeeded"),
        Err(e) => e,
    }
}

/// Assert the diagram is rejected by the schema layer specifically.
fn assert_schema_rejected(json: &str) {
    match assert_rejected(json) {
        EngineError::Schema(_) => {}
        other => panic!("expected a schema rejection, got: {other}"),
    }
}

fn assert_validation_contains(json: &str, expected: &str) {
    match assert_rejected(json) {
        EngineError::Validation(v) => assert!(
            v.iter().any(|m| m.contains(expected)),
            "expected {expected:?}, got: {v:?}"
        ),
        other => panic!("expected a validation error, got: {other}"),
    }
}

fn assert_single_validation_contains(json: &str, expected: &str) {
    match assert_rejected(json) {
        EngineError::Validation(v) => {
            assert_eq!(v.len(), 1, "expected one validation message, got: {v:?}");
            assert!(v[0].contains(expected), "expected {expected:?}, got: {v:?}");
        }
        other => panic!("expected a validation error, got: {other}"),
    }
}

fn load_fixture_diagram(fixture_json: &str) -> sim_engine::Diagram {
    let fixture = serde_json::from_str::<serde_json::Value>(fixture_json).unwrap();
    load_value(fixture["diagram"].clone()).expect("fixture diagram loads")
}

fn assert_value_validation_contains(value: serde_json::Value, expected: &str) {
    match load_value(value) {
        Ok(_) => panic!("expected load_value to reject the diagram, but it succeeded"),
        Err(EngineError::Validation(v)) => assert!(
            v.iter().any(|m| m.contains(expected)),
            "expected {expected:?}, got: {v:?}"
        ),
        Err(other) => panic!("expected a validation error, got: {other}"),
    }
}

fn trigger_diagram_value(label: &str, drain_mode: &str) -> serde_json::Value {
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

#[test]
fn golden_tap_and_bucket_loads() {
    let diagram = load(GOLDEN).expect("canonical tap & bucket must load");
    assert_eq!(diagram.version, 1);
    assert_eq!(diagram.nodes.len(), 2);
    assert_eq!(diagram.connections.len(), 1);
    assert_eq!(diagram.name.as_deref(), Some("tap & bucket"));

    // The pool starts at 0 and is charted; the source holds nothing.
    let pool = diagram
        .nodes
        .iter()
        .find(|n| n.id() == "pool")
        .expect("pool node present");
    assert!(pool.is_pool());
    assert!(pool.show_in_chart());
    assert_eq!(pool.initial_count(), Some(0));

    let src = diagram
        .nodes
        .iter()
        .find(|n| n.id() == "src")
        .expect("source node present");
    assert!(src.is_source());
    assert!(!src.show_in_chart());
    assert_eq!(src.initial_count(), None);

    // The connection's raw flow-rate label is preserved as a string.
    assert_eq!(diagram.connections[0].label, "1");
}

#[test]
fn loads_with_optional_fields_absent() {
    // id/name optional; pool label optional; source label optional; showInChart
    // omitted (defaults to false on a pool here).
    let diagram = r#"{
      "version": 1,
      "nodes": [
        { "id": "src", "type": "source", "activationMode": "automatic" },
        { "id": "pool", "type": "pool", "resources": { "default": 7 } }
      ],
      "connections": [
        { "id": "c1", "kind": "resource", "originId": "src", "targetId": "pool", "label": "3" }
      ]
    }"#;
    let d = load(diagram).expect("minimal valid diagram loads");
    assert_eq!(d.id, None);
    assert_eq!(d.name, None);
    let pool = d.nodes.iter().find(|n| n.id() == "pool").unwrap();
    assert!(!pool.show_in_chart());
    assert_eq!(pool.initial_count(), Some(7));
}

#[test]
fn invalid_json_is_a_parse_error() {
    match load("{ not valid json") {
        Err(EngineError::Parse(_)) => {}
        other => panic!("expected a parse error, got: {other:?}"),
    }
}

#[test]
fn load_value_matches_load() {
    // load(&str) is a thin wrapper over load_value(Value); the adapter seam
    // (already-parsed value) must produce the same result.
    let value: serde_json::Value = serde_json::from_str(GOLDEN).unwrap();
    let from_value = load_value(value).expect("load_value accepts the golden diagram");
    let from_str = load(GOLDEN).expect("load accepts the golden diagram");
    assert_eq!(from_value, from_str);
}

// ---- Schema rejections ----

#[test]
fn rejects_unknown_node_type() {
    let f = GOLDEN.replace(r#""type": "source""#, r#""type": "widget""#);
    assert_schema_rejected(&f);
}

#[test]
fn rejects_fractional_resource() {
    let f = GOLDEN.replace(r#""default": 0 }"#, r#""default": 1.5 }"#);
    assert_schema_rejected(&f);
}

#[test]
fn rejects_negative_resource() {
    let f = GOLDEN.replace(r#""default": 0 }"#, r#""default": -1 }"#);
    assert_schema_rejected(&f);
}

#[test]
fn rejects_numeric_flow_rate() {
    // label as a JSON number, not a string.
    let f = GOLDEN.replace(r#""label": "1" }"#, r#""label": 1 }"#);
    assert_schema_rejected(&f);
}

#[test]
fn rejects_fractional_flow_rate() {
    let f = GOLDEN.replace(r#""label": "1" }"#, r#""label": "1.5" }"#);
    assert_schema_rejected(&f);
}

#[test]
fn rejects_negative_flow_rate() {
    let f = GOLDEN.replace(r#""label": "1" }"#, r#""label": "-1" }"#);
    assert_schema_rejected(&f);
}

#[test]
fn rejects_leading_zero_flow_rate() {
    let f = GOLDEN.replace(r#""label": "1" }"#, r#""label": "01" }"#);
    assert_schema_rejected(&f);
}

#[test]
fn rejects_source_carrying_resources() {
    let f = GOLDEN.replace(
        r#"{ "id": "src", "type": "source", "label": "Tap", "activationMode": "automatic" }"#,
        r#"{ "id": "src", "type": "source", "label": "Tap", "activationMode": "automatic", "resources": { "default": 0 } }"#,
    );
    assert_schema_rejected(&f);
}

#[test]
fn rejects_pool_missing_resources() {
    let f = GOLDEN.replace(
        r#"{ "id": "pool", "type": "pool", "label": "Bucket", "showInChart": true, "resources": { "default": 0 } }"#,
        r#"{ "id": "pool", "type": "pool", "label": "Bucket", "showInChart": true }"#,
    );
    assert_schema_rejected(&f);
}

#[test]
fn rejects_activation_mode_on_pool() {
    let f = GOLDEN.replace(
        r#"{ "id": "pool", "type": "pool", "label": "Bucket", "showInChart": true, "resources": { "default": 0 } }"#,
        r#"{ "id": "pool", "type": "pool", "label": "Bucket", "showInChart": true, "activationMode": "automatic", "resources": { "default": 0 } }"#,
    );
    assert_schema_rejected(&f);
}

#[test]
fn rejects_show_in_chart_true_on_source() {
    let f = GOLDEN.replace(
        r#"{ "id": "src", "type": "source", "label": "Tap", "activationMode": "automatic" }"#,
        r#"{ "id": "src", "type": "source", "label": "Tap", "activationMode": "automatic", "showInChart": true }"#,
    );
    assert_schema_rejected(&f);
}

#[test]
fn rejects_unknown_top_level_field() {
    let f = GOLDEN.replace(r#""version": 1,"#, r#""version": 1, "settings": {},"#);
    assert_schema_rejected(&f);
}

#[test]
fn rejects_wrong_version() {
    let f = GOLDEN.replace(r#""version": 1,"#, r#""version": 2,"#);
    assert_schema_rejected(&f);
}

#[test]
fn rejects_wrong_connection_kind() {
    let f = GOLDEN.replace(r#""kind": "resource""#, r#""kind": "trigger""#);
    assert_schema_rejected(&f);
}

#[test]
fn rejects_absent_flow_rate_label() {
    // `label` is required on a connection (M1 does not rely on the rate-1
    // default); a connection with no label is rejected.
    let f = GOLDEN.replace(
        r#"{ "id": "c1", "kind": "resource", "originId": "src", "targetId": "pool", "label": "1" }"#,
        r#"{ "id": "c1", "kind": "resource", "originId": "src", "targetId": "pool" }"#,
    );
    assert_schema_rejected(&f);
}

#[test]
fn rejects_extra_key_in_closed_resources_object() {
    // resources is a closed object: `default` is the only permitted key.
    let f = GOLDEN.replace(
        r#""resources": { "default": 0 }"#,
        r#""resources": { "default": 0, "black": 1 }"#,
    );
    assert_schema_rejected(&f);
}

#[test]
fn rejects_missing_version() {
    let f = GOLDEN.replace(r#""version": 1,"#, "");
    assert_schema_rejected(&f);
}

#[test]
fn loads_bathtub_with_drain_and_all_label() {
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
    let d = load(diagram).expect("valid bathtub diagram loads");
    let drain = d.nodes.iter().find(|n| n.id() == "drain").unwrap();
    assert!(drain.is_drain());
    assert!(!drain.show_in_chart());
    assert_eq!(drain.initial_count(), None);
}

#[test]
fn loads_converter_and_it_is_not_charted() {
    let diagram = r#"{
      "version": 1,
      "nodes": [
        { "id": "raw", "type": "pool", "showInChart": true, "resources": { "default": 3 } },
        { "id": "conv", "type": "converter", "activationMode": "automatic" },
        { "id": "product", "type": "pool", "showInChart": true, "resources": { "default": 0 } }
      ],
      "connections": [
        { "id": "in", "kind": "resource", "originId": "raw", "targetId": "conv", "label": "2" },
        { "id": "out", "kind": "resource", "originId": "conv", "targetId": "product", "label": "1" }
      ]
    }"#;
    let d = load(diagram).expect("valid converter diagram loads");
    let converter = d.nodes.iter().find(|n| n.id() == "conv").unwrap();
    assert!(converter.is_converter());
    assert!(!converter.show_in_chart());
    assert_eq!(converter.initial_count(), None);
}

#[test]
fn loads_delay_and_round_trips_fields() {
    let diagram = r#"{
      "version": 1,
      "nodes": [
        { "id": "inbox", "type": "pool", "resources": { "default": 5 } },
        { "id": "dly", "type": "delay", "label": "Delay", "activationMode": "automatic", "showInChart": true },
        { "id": "outbox", "type": "pool", "resources": { "default": 0 } }
      ],
      "connections": [
        { "id": "in", "kind": "resource", "originId": "inbox", "targetId": "dly", "label": "1" },
        { "id": "out", "kind": "resource", "originId": "dly", "targetId": "outbox", "label": "3" }
      ]
    }"#;
    let d = load(diagram).expect("valid delay diagram loads");
    let delay = d.nodes.iter().find(|n| n.id() == "dly").unwrap();
    assert!(delay.is_delay());
    assert!(delay.show_in_chart());
    assert_eq!(delay.initial_count(), None);

    let round_trip = serde_json::to_value(&d).unwrap();
    assert_eq!(round_trip["nodes"][1]["type"], "delay");
    assert_eq!(round_trip["nodes"][1]["showInChart"], true);
    assert!(round_trip["nodes"][1].get("resources").is_none());
}

#[test]
fn loads_end_condition_with_state_connection_and_explicit_show_in_chart_false() {
    let diagram = r#"{
      "version": 1,
      "nodes": [
        { "id": "pool", "type": "pool", "showInChart": true, "resources": { "default": 0 } },
        { "id": "ec", "type": "endCondition", "label": "Done", "showInChart": false }
      ],
      "connections": [
        { "id": "stop", "kind": "state", "originId": "pool", "targetId": "ec", "label": ">=5" }
      ]
    }"#;
    let d = load(diagram).expect("valid endCondition diagram loads");
    let end_condition = d.nodes.iter().find(|n| n.id() == "ec").unwrap();
    assert!(end_condition.is_end_condition());
    assert!(!end_condition.show_in_chart());
    assert_eq!(end_condition.initial_count(), None);
}

#[test]
fn loads_passive_register_and_round_trips_fields() {
    let diagram = r#"{
      "version": 1,
      "nodes": [
        { "id": "pool", "type": "pool", "resources": { "default": 2 } },
        { "id": "reg", "type": "register", "label": "Ready", "mode": "passive", "formula": "a>=1", "showInChart": true },
        { "id": "done", "type": "endCondition" }
      ],
      "connections": [
        { "id": "pool_reg", "kind": "state", "originId": "pool", "targetId": "reg", "label": "a" },
        { "id": "reg_done", "kind": "state", "originId": "reg", "targetId": "done", "label": ">=1" }
      ]
    }"#;
    let d = load(diagram).expect("valid passive register diagram loads");
    let register = d.nodes.iter().find(|n| n.id() == "reg").unwrap();
    assert!(register.is_register());
    assert!(register.show_in_chart());
    assert_eq!(register.initial_count(), None);

    let round_tripped = serde_json::to_value(&d).unwrap();
    assert_eq!(
        round_tripped["nodes"][1]["mode"],
        serde_json::json!("passive")
    );
    assert_eq!(
        round_tripped["nodes"][1]["formula"],
        serde_json::json!("a>=1")
    );
}

#[test]
fn loads_source_and_drain_state_activators() {
    let diagram = r#"{
      "version": 1,
      "nodes": [
        { "id": "ctrl", "type": "pool", "resources": { "default": 0 } },
        { "id": "src", "type": "source", "activationMode": "automatic" },
        { "id": "pool", "type": "pool", "resources": { "default": 3 } },
        { "id": "drain", "type": "drain", "activationMode": "automatic" }
      ],
      "connections": [
        { "id": "gate_src", "kind": "state", "originId": "ctrl", "targetId": "src", "label": ">=1" },
        { "id": "gate_drain", "kind": "state", "originId": "ctrl", "targetId": "drain", "label": "<=9" },
        { "id": "fill", "kind": "resource", "originId": "src", "targetId": "pool", "label": "1" },
        { "id": "empty", "kind": "resource", "originId": "pool", "targetId": "drain", "label": "1" }
      ]
    }"#;
    let d = load(diagram).expect("valid source/drain activators load");
    assert_eq!(
        d.connections
            .iter()
            .filter(|conn| conn.kind == sim_engine::model::ConnectionKind::State)
            .count(),
        2
    );
}

#[test]
fn rejects_register_interactive_mode() {
    let diagram = r#"{
      "version": 1,
      "nodes": [
        { "id": "pool", "type": "pool", "resources": { "default": 0 } },
        { "id": "reg", "type": "register", "mode": "interactive", "formula": "a>=0" }
      ],
      "connections": [
        { "id": "pool_reg", "kind": "state", "originId": "pool", "targetId": "reg", "label": "a" }
      ]
    }"#;
    assert_schema_rejected(diagram);
}

#[test]
fn rejects_register_missing_formula() {
    let diagram = r#"{
      "version": 1,
      "nodes": [
        { "id": "pool", "type": "pool", "resources": { "default": 0 } },
        { "id": "reg", "type": "register", "mode": "passive" }
      ],
      "connections": [
        { "id": "pool_reg", "kind": "state", "originId": "pool", "targetId": "reg", "label": "a" }
      ]
    }"#;
    assert_schema_rejected(diagram);
}

#[test]
fn rejects_register_input_from_non_pool() {
    let diagram = r#"{
      "version": 1,
      "nodes": [
        { "id": "src", "type": "source", "activationMode": "automatic" },
        { "id": "pool", "type": "pool", "resources": { "default": 0 } },
        { "id": "reg", "type": "register", "mode": "passive", "formula": "a>=0" },
        { "id": "done", "type": "endCondition" }
      ],
      "connections": [
        { "id": "src_reg", "kind": "state", "originId": "src", "targetId": "reg", "label": "a" },
        { "id": "reg_done", "kind": "state", "originId": "reg", "targetId": "done", "label": ">=1" }
      ]
    }"#;
    assert_validation_contains(diagram, "register input origin");
}

#[test]
fn rejects_non_letter_register_input_label() {
    let diagram = r#"{
      "version": 1,
      "nodes": [
        { "id": "pool", "type": "pool", "resources": { "default": 0 } },
        { "id": "reg", "type": "register", "mode": "passive", "formula": "a>=0" },
        { "id": "done", "type": "endCondition" }
      ],
      "connections": [
        { "id": "pool_reg", "kind": "state", "originId": "pool", "targetId": "reg", "label": ">=1" },
        { "id": "reg_done", "kind": "state", "originId": "reg", "targetId": "done", "label": ">=1" }
      ]
    }"#;
    assert_validation_contains(diagram, "single lowercase letter");
}

#[test]
fn rejects_letter_label_targeting_non_register() {
    let diagram = r#"{
      "version": 1,
      "nodes": [
        { "id": "pool", "type": "pool", "resources": { "default": 0 } },
        { "id": "src", "type": "source", "activationMode": "automatic" }
      ],
      "connections": [
        { "id": "bad", "kind": "state", "originId": "pool", "targetId": "src", "label": "a" }
      ]
    }"#;
    assert_validation_contains(diagram, "must target a register");
}

#[test]
fn rejects_register_formula_referencing_undeclared_letter() {
    let diagram = r#"{
      "version": 1,
      "nodes": [
        { "id": "pool", "type": "pool", "resources": { "default": 0 } },
        { "id": "reg", "type": "register", "mode": "passive", "formula": "a>=0 and b==0" },
        { "id": "done", "type": "endCondition" }
      ],
      "connections": [
        { "id": "pool_reg", "kind": "state", "originId": "pool", "targetId": "reg", "label": "a" },
        { "id": "reg_done", "kind": "state", "originId": "reg", "targetId": "done", "label": ">=1" }
      ]
    }"#;
    assert_validation_contains(diagram, "undeclared input letter 'b'");
}

#[test]
fn rejects_malformed_register_formula() {
    let diagram = r#"{
      "version": 1,
      "nodes": [
        { "id": "pool", "type": "pool", "resources": { "default": 0 } },
        { "id": "reg", "type": "register", "mode": "passive", "formula": "a>=0 or a==2" },
        { "id": "done", "type": "endCondition" }
      ],
      "connections": [
        { "id": "pool_reg", "kind": "state", "originId": "pool", "targetId": "reg", "label": "a" },
        { "id": "reg_done", "kind": "state", "originId": "reg", "targetId": "done", "label": ">=1" }
      ]
    }"#;
    assert_validation_contains(diagram, "formula");
}

#[test]
fn rejects_register_without_output_activator() {
    let diagram = r#"{
      "version": 1,
      "nodes": [
        { "id": "pool", "type": "pool", "resources": { "default": 0 } },
        { "id": "reg", "type": "register", "mode": "passive", "formula": "a>=0" }
      ],
      "connections": [
        { "id": "pool_reg", "kind": "state", "originId": "pool", "targetId": "reg", "label": "a" }
      ]
    }"#;
    assert_validation_contains(diagram, "output activator state connections");
}

#[test]
fn rejects_duplicate_register_input_letter() {
    let diagram = r#"{
      "version": 1,
      "nodes": [
        { "id": "a", "type": "pool", "resources": { "default": 0 } },
        { "id": "b", "type": "pool", "resources": { "default": 0 } },
        { "id": "reg", "type": "register", "mode": "passive", "formula": "x>=0" },
        { "id": "done", "type": "endCondition" }
      ],
      "connections": [
        { "id": "a_reg", "kind": "state", "originId": "a", "targetId": "reg", "label": "x" },
        { "id": "b_reg", "kind": "state", "originId": "b", "targetId": "reg", "label": "x" },
        { "id": "reg_done", "kind": "state", "originId": "reg", "targetId": "done", "label": ">=1" }
      ]
    }"#;
    assert_validation_contains(diagram, "duplicate input letter 'x'");
}

#[test]
fn loads_passive_drain_trigger_and_round_trips_activation_mode() {
    let diagram = load_value(trigger_diagram_value("*", "passive")).expect("trigger diagram loads");
    let drain = diagram
        .nodes
        .iter()
        .find(|node| node.id() == "bleed")
        .unwrap();
    match drain {
        sim_engine::model::Node::Drain(drain) => {
            assert_eq!(
                drain.activation_mode,
                sim_engine::model::ActivationMode::Passive
            );
        }
        other => panic!("expected drain, got: {other:?}"),
    }

    let round_tripped = serde_json::to_value(&diagram).unwrap();
    assert_eq!(
        round_tripped["nodes"][3]["activationMode"],
        serde_json::json!("passive")
    );
}

#[test]
fn rejects_trigger_targeting_automatic_drain() {
    assert_value_validation_contains(
        trigger_diagram_value("*", "automatic"),
        "must be a passive drain",
    );
}

#[test]
fn rejects_trigger_targeting_non_drain() {
    let mut diagram = trigger_diagram_value("*", "passive");
    diagram["connections"][2]["targetId"] = serde_json::json!("t");
    assert_value_validation_contains(diagram, "must target a passive drain");
}

#[test]
fn rejects_passive_drain_without_trigger() {
    let mut diagram = trigger_diagram_value("*", "passive");
    diagram["connections"].as_array_mut().unwrap().pop();
    assert_value_validation_contains(diagram, "trigger state connections");
}

#[test]
fn rejects_passive_drain_with_activator() {
    let mut diagram = trigger_diagram_value("*", "passive");
    diagram["connections"][2]["label"] = serde_json::json!(">=1");
    assert_value_validation_contains(diagram, "automatic drain");
}

#[test]
fn rejects_passive_drain_with_multiple_triggers() {
    let mut diagram = trigger_diagram_value("*", "passive");
    diagram["connections"]
        .as_array_mut()
        .unwrap()
        .push(serde_json::json!({
            "id": "trig2", "kind": "state", "originId": "m", "targetId": "bleed", "label": "!"
        }));
    assert_value_validation_contains(diagram, "trigger state connections");
}

#[test]
fn rejects_passive_drain_without_single_inbound_resource() {
    let mut diagram = trigger_diagram_value("*", "passive");
    diagram["connections"][1]["targetId"] = serde_json::json!("t");
    assert_value_validation_contains(diagram, "inbound pool-to-drain resource connections");
}

#[test]
fn rejects_trigger_origin_without_single_fixed_pool_input() {
    let mut missing = trigger_diagram_value("*", "passive");
    missing["connections"][0]["targetId"] = serde_json::json!("t");
    assert_value_validation_contains(missing, "trigger origin pool");

    let mut all_label = trigger_diagram_value("*", "passive");
    all_label["connections"][0]["label"] = serde_json::json!("all");
    assert_value_validation_contains(all_label, "fixed integer resource label");
}

#[test]
fn rejects_trigger_label_on_resource_connection() {
    let mut diagram = trigger_diagram_value("*", "passive");
    diagram["connections"][0]["label"] = serde_json::json!("*");
    assert!(load_value(diagram).is_err());
}

#[test]
fn loads_modifier_fixture_diagrams() {
    load_fixture_diagram(include_str!(
        "../../sim-spec/fixtures/engine-of-growth.json"
    ));
    load_fixture_diagram(include_str!(
        "../../sim-spec/fixtures/node-modifier-integer.json"
    ));
    load_fixture_diagram(include_str!(
        "../../sim-spec/fixtures/node-modifier-fractional.json"
    ));
}

#[test]
fn loads_node_and_integer_label_modifiers() {
    let diagram = r#"{
      "version": 1,
      "nodes": [
        { "id": "src", "type": "source", "activationMode": "automatic" },
        { "id": "a", "type": "pool", "resources": { "default": 0 } },
        { "id": "b", "type": "pool", "resources": { "default": 0 } }
      ],
      "connections": [
        { "id": "feed_a", "kind": "resource", "originId": "src", "targetId": "a", "label": "1" },
        { "id": "feed_b", "kind": "resource", "originId": "src", "targetId": "b", "label": "2" },
        { "id": "node_mod", "kind": "state", "originId": "a", "targetId": "b", "label": "-1/2" },
        { "id": "label_mod", "kind": "state", "originId": "a", "targetId": "feed_a", "label": "+3" }
      ]
    }"#;

    load(diagram).expect("node and integer label modifiers load");
}

#[test]
fn rejects_fractional_label_modifier() {
    let diagram = r#"{
      "version": 1,
      "nodes": [
        { "id": "src", "type": "source", "activationMode": "automatic" },
        { "id": "pool", "type": "pool", "resources": { "default": 0 } }
      ],
      "connections": [
        { "id": "grow", "kind": "resource", "originId": "src", "targetId": "pool", "label": "1" },
        { "id": "bad", "kind": "state", "originId": "pool", "targetId": "grow", "label": "+1/2" }
      ]
    }"#;
    match assert_rejected(diagram) {
        EngineError::Validation(v) => assert!(
            v.iter().any(|m| m.contains("integer modifier")),
            "got: {v:?}"
        ),
        other => panic!("expected a validation error, got: {other}"),
    }
}

#[test]
fn rejects_label_modifier_targeting_non_fixed_resource_label() {
    let diagram = r#"{
      "version": 1,
      "defaultDie": 6,
      "nodes": [
        { "id": "src", "type": "source", "activationMode": "automatic" },
        { "id": "pool", "type": "pool", "resources": { "default": 0 } }
      ],
      "connections": [
        { "id": "dice_feed", "kind": "resource", "originId": "src", "targetId": "pool", "label": "D" },
        { "id": "bad", "kind": "state", "originId": "pool", "targetId": "dice_feed", "label": "+1" }
      ]
    }"#;
    match assert_rejected(diagram) {
        EngineError::Validation(v) => assert!(
            v.iter().any(|m| m.contains("fixed integer resource label")),
            "got: {v:?}"
        ),
        other => panic!("expected a validation error, got: {other}"),
    }
}

#[test]
fn rejects_modifier_label_targeting_condition_nodes() {
    for (target_node, extra_nodes, extra_connections) in [
        (
            "src",
            r#"{ "id": "src", "type": "source", "activationMode": "automatic" }"#,
            "",
        ),
        (
            "drain",
            r#"{ "id": "drain", "type": "drain", "activationMode": "automatic" }"#,
            "",
        ),
        (
            "ec",
            r#"{ "id": "ec", "type": "endCondition" }"#,
            r#",
                { "id": "valid_stop", "kind": "state", "originId": "pool", "targetId": "ec", "label": ">=1" }"#,
        ),
    ] {
        let diagram = format!(
            r#"{{
              "version": 1,
              "nodes": [
                {{ "id": "pool", "type": "pool", "resources": {{ "default": 0 }} }},
                {extra_nodes}
              ],
              "connections": [
                {{ "id": "bad", "kind": "state", "originId": "pool", "targetId": "{target_node}", "label": "+1" }}
                {extra_connections}
              ]
            }}"#
        );
        assert_single_validation_contains(&diagram, "condition label");
    }
}

#[test]
fn rejects_modifier_targeting_converter_or_missing_resource_connection() {
    let converter_target = r#"{
      "version": 1,
      "nodes": [
        { "id": "src", "type": "source", "activationMode": "automatic" },
        { "id": "pool", "type": "pool", "resources": { "default": 0 } },
        { "id": "conv", "type": "converter", "activationMode": "automatic" },
        { "id": "product", "type": "pool", "resources": { "default": 0 } }
      ],
      "connections": [
        { "id": "in", "kind": "resource", "originId": "pool", "targetId": "conv", "label": "1" },
        { "id": "out", "kind": "resource", "originId": "conv", "targetId": "product", "label": "1" },
        { "id": "bad", "kind": "state", "originId": "pool", "targetId": "conv", "label": "+1" }
      ]
    }"#;
    assert_single_validation_contains(converter_target, "state endpoint pair");

    let missing_target = r#"{
      "version": 1,
      "nodes": [
        { "id": "pool", "type": "pool", "resources": { "default": 0 } }
      ],
      "connections": [
        { "id": "bad", "kind": "state", "originId": "pool", "targetId": "missing", "label": "+1" }
      ]
    }"#;
    assert_single_validation_contains(missing_target, "references no node or resource connection");
}

#[test]
fn rejects_modifier_targeting_non_resource_connection() {
    let diagram = r#"{
      "version": 1,
      "nodes": [
        { "id": "src", "type": "source", "activationMode": "automatic" },
        { "id": "pool", "type": "pool", "resources": { "default": 0 } }
      ],
      "connections": [
        { "id": "gate", "kind": "state", "originId": "pool", "targetId": "src", "label": ">=1" },
        { "id": "bad", "kind": "state", "originId": "pool", "targetId": "gate", "label": "+1" }
      ]
    }"#;

    assert_validation_contains(diagram, "references no node or resource connection");
}

#[test]
fn rejects_label_modifier_targeting_all_or_dice_resource_labels() {
    for (target_label, default_die) in [("all", ""), ("D", r#""defaultDie": 6,"#), ("D6", "")] {
        let diagram = format!(
            r#"{{
              "version": 1,
              {default_die}
              "nodes": [
                {{ "id": "src", "type": "source", "activationMode": "automatic" }},
                {{ "id": "pool", "type": "pool", "resources": {{ "default": 0 }} }},
                {{ "id": "drain", "type": "drain", "activationMode": "automatic" }}
              ],
              "connections": [
                {{ "id": "target", "kind": "resource", "originId": "pool", "targetId": "drain", "label": "{target_label}" }},
                {{ "id": "bad", "kind": "state", "originId": "pool", "targetId": "target", "label": "+1" }}
              ]
            }}"#
        );
        assert_validation_contains(&diagram, "fixed integer resource label");
    }
}

#[test]
fn rejects_non_pool_modifier_origin() {
    let diagram = r#"{
      "version": 1,
      "nodes": [
        { "id": "src", "type": "source", "activationMode": "automatic" },
        { "id": "pool", "type": "pool", "resources": { "default": 0 } }
      ],
      "connections": [
        { "id": "bad", "kind": "state", "originId": "src", "targetId": "pool", "label": "+1" }
      ]
    }"#;

    assert_validation_contains(diagram, "origin must be a pool");
}

#[test]
fn rejects_condition_label_targeting_modifier_endpoints() {
    let pool_target = r#"{
      "version": 1,
      "nodes": [
        { "id": "pool", "type": "pool", "resources": { "default": 0 } },
        { "id": "other_pool", "type": "pool", "resources": { "default": 0 } }
      ],
      "connections": [
        { "id": "bad", "kind": "state", "originId": "pool", "targetId": "other_pool", "label": ">=1" }
      ]
    }"#;
    assert_validation_contains(pool_target, "modifier label");

    let connection_target = r#"{
      "version": 1,
      "nodes": [
        { "id": "src", "type": "source", "activationMode": "automatic" },
        { "id": "pool", "type": "pool", "resources": { "default": 0 } }
      ],
      "connections": [
        { "id": "target", "kind": "resource", "originId": "src", "targetId": "pool", "label": "1" },
        { "id": "bad", "kind": "state", "originId": "pool", "targetId": "target", "label": ">=1" }
      ]
    }"#;
    assert_validation_contains(connection_target, "modifier label");
}

#[test]
fn rejects_unrelated_cross_kind_id_collision_in_modifier_diagram() {
    let diagram = r#"{
      "version": 1,
      "nodes": [
        { "id": "src", "type": "source", "activationMode": "automatic" },
        { "id": "pool", "type": "pool", "resources": { "default": 0 } },
        { "id": "other_pool", "type": "pool", "resources": { "default": 0 } },
        { "id": "shadowed", "type": "pool", "resources": { "default": 0 } }
      ],
      "connections": [
        { "id": "feed", "kind": "resource", "originId": "src", "targetId": "pool", "label": "1" },
        { "id": "shadowed", "kind": "resource", "originId": "src", "targetId": "other_pool", "label": "1" },
        { "id": "mod", "kind": "state", "originId": "pool", "targetId": "other_pool", "label": "+1" }
      ]
    }"#;

    assert_validation_contains(diagram, "ambiguous id 'shadowed'");
}

#[test]
fn rejects_ambiguous_modifier_target_id() {
    let diagram = r#"{
      "version": 1,
      "nodes": [
        { "id": "src", "type": "source", "activationMode": "automatic" },
        { "id": "pool", "type": "pool", "resources": { "default": 0 } },
        { "id": "target", "type": "pool", "resources": { "default": 0 } }
      ],
      "connections": [
        { "id": "target", "kind": "resource", "originId": "src", "targetId": "pool", "label": "1" },
        { "id": "bad", "kind": "state", "originId": "pool", "targetId": "target", "label": "+1" }
      ]
    }"#;

    assert_validation_contains(diagram, "ambiguous");
}

#[test]
fn rejects_modifier_diagram_with_node_connection_id_collision() {
    let diagram = r#"{
      "version": 1,
      "nodes": [
        { "id": "src", "type": "source", "activationMode": "automatic" },
        { "id": "pool", "type": "pool", "resources": { "default": 0 } },
        { "id": "grow", "type": "pool", "resources": { "default": 0 } }
      ],
      "connections": [
        { "id": "grow", "kind": "resource", "originId": "src", "targetId": "pool", "label": "1" },
        { "id": "bad", "kind": "state", "originId": "pool", "targetId": "grow", "label": "+1" }
      ]
    }"#;
    match assert_rejected(diagram) {
        EngineError::Validation(v) => {
            assert!(v.iter().any(|m| m.contains("ambiguous")), "got: {v:?}")
        }
        other => panic!("expected a validation error, got: {other}"),
    }
}

#[test]
fn rejects_node_modifier_chaining() {
    let diagram = r#"{
      "version": 1,
      "nodes": [
        { "id": "src", "type": "source", "activationMode": "automatic" },
        { "id": "a", "type": "pool", "resources": { "default": 0 } },
        { "id": "b", "type": "pool", "resources": { "default": 0 } },
        { "id": "c", "type": "pool", "resources": { "default": 0 } }
      ],
      "connections": [
        { "id": "feed_a", "kind": "resource", "originId": "src", "targetId": "a", "label": "1" },
        { "id": "mod_b", "kind": "state", "originId": "a", "targetId": "b", "label": "+1" },
        { "id": "bad", "kind": "state", "originId": "b", "targetId": "c", "label": "+1" }
      ]
    }"#;
    match assert_rejected(diagram) {
        EngineError::Validation(v) => assert!(
            v.iter().any(|m| m.contains("modifier chaining")),
            "got: {v:?}"
        ),
        other => panic!("expected a validation error, got: {other}"),
    }
}

#[test]
fn allows_condition_activator_from_node_modified_pool() {
    let diagram = r#"{
      "version": 1,
      "nodes": [
        { "id": "src", "type": "source", "activationMode": "automatic" },
        { "id": "a", "type": "pool", "resources": { "default": 0 } },
        { "id": "b", "type": "pool", "resources": { "default": 0 } }
      ],
      "connections": [
        { "id": "feed_a", "kind": "resource", "originId": "src", "targetId": "a", "label": "1" },
        { "id": "mod_b", "kind": "state", "originId": "a", "targetId": "b", "label": "+1" },
        { "id": "activate_src", "kind": "state", "originId": "b", "targetId": "src", "label": ">=1" }
      ]
    }"#;

    load(diagram).expect("condition activator from a node-modified pool remains valid");
}

#[test]
fn rejects_end_condition_with_resources() {
    let diagram = r#"{
      "version": 1,
      "nodes": [
        { "id": "pool", "type": "pool", "resources": { "default": 0 } },
        { "id": "ec", "type": "endCondition", "resources": { "default": 0 } }
      ],
      "connections": [
        { "id": "stop", "kind": "state", "originId": "pool", "targetId": "ec", "label": ">=5" }
      ]
    }"#;
    assert_schema_rejected(diagram);
}

#[test]
fn rejects_malformed_condition_label() {
    let diagram = r#"{
      "version": 1,
      "nodes": [
        { "id": "pool", "type": "pool", "resources": { "default": 0 } },
        { "id": "ec", "type": "endCondition" }
      ],
      "connections": [
        { "id": "stop", "kind": "state", "originId": "pool", "targetId": "ec", "label": "D" }
      ]
    }"#;
    assert_schema_rejected(diagram);
}

#[test]
fn rejects_source_activator_with_non_pool_origin() {
    let diagram = r#"{
      "version": 1,
      "nodes": [
        { "id": "src_a", "type": "source", "activationMode": "automatic" },
        { "id": "src_b", "type": "source", "activationMode": "automatic" }
      ],
      "connections": [
        { "id": "bad", "kind": "state", "originId": "src_a", "targetId": "src_b", "label": ">=1" }
      ]
    }"#;
    match assert_rejected(diagram) {
        EngineError::Validation(v) => assert!(
            v.iter()
                .any(|m| m.contains("activator origins must be pool nodes or register nodes")),
            "got: {v:?}"
        ),
        other => panic!("expected a validation error, got: {other}"),
    }
}

#[test]
fn rejects_activator_targeting_pool() {
    let diagram = r#"{
      "version": 1,
      "nodes": [
        { "id": "ctrl", "type": "pool", "resources": { "default": 0 } },
        { "id": "pool", "type": "pool", "resources": { "default": 0 } }
      ],
      "connections": [
        { "id": "bad", "kind": "state", "originId": "ctrl", "targetId": "pool", "label": ">=1" }
      ]
    }"#;
    match assert_rejected(diagram) {
        EngineError::Validation(v) => {
            assert!(v.iter().any(|m| m.contains("modifier label")), "got: {v:?}")
        }
        other => panic!("expected a validation error, got: {other}"),
    }
}

#[test]
fn rejects_end_condition_without_state_connection() {
    let diagram = r#"{
      "version": 1,
      "nodes": [
        { "id": "ec", "type": "endCondition" }
      ],
      "connections": []
    }"#;
    match assert_rejected(diagram) {
        EngineError::Validation(v) => assert!(
            v.iter().any(|m| m.contains("inbound state connections")),
            "got: {v:?}"
        ),
        other => panic!("expected a validation error, got: {other}"),
    }
}

#[test]
fn rejects_show_in_chart_true_on_converter() {
    let diagram = r#"{
      "version": 1,
      "nodes": [
        { "id": "raw", "type": "pool", "resources": { "default": 3 } },
        { "id": "conv", "type": "converter", "activationMode": "automatic", "showInChart": true },
        { "id": "product", "type": "pool", "resources": { "default": 0 } }
      ],
      "connections": [
        { "id": "in", "kind": "resource", "originId": "raw", "targetId": "conv", "label": "2" },
        { "id": "out", "kind": "resource", "originId": "conv", "targetId": "product", "label": "1" }
      ]
    }"#;
    assert_schema_rejected(diagram);
}

#[test]
fn rejects_converter_carrying_resources() {
    let diagram = r#"{
      "version": 1,
      "nodes": [
        { "id": "raw", "type": "pool", "resources": { "default": 3 } },
        { "id": "conv", "type": "converter", "activationMode": "automatic", "resources": { "default": 0 } },
        { "id": "product", "type": "pool", "resources": { "default": 0 } }
      ],
      "connections": [
        { "id": "in", "kind": "resource", "originId": "raw", "targetId": "conv", "label": "2" },
        { "id": "out", "kind": "resource", "originId": "conv", "targetId": "product", "label": "1" }
      ]
    }"#;
    assert_schema_rejected(diagram);
}

#[test]
fn rejects_delay_carrying_resources() {
    let diagram = r#"{
      "version": 1,
      "nodes": [
        { "id": "inbox", "type": "pool", "resources": { "default": 5 } },
        { "id": "dly", "type": "delay", "activationMode": "automatic", "resources": { "default": 0 } },
        { "id": "outbox", "type": "pool", "resources": { "default": 0 } }
      ],
      "connections": [
        { "id": "in", "kind": "resource", "originId": "inbox", "targetId": "dly", "label": "1" },
        { "id": "out", "kind": "resource", "originId": "dly", "targetId": "outbox", "label": "3" }
      ]
    }"#;
    assert_schema_rejected(diagram);
}

#[test]
fn rejects_delay_without_output() {
    let diagram = r#"{
      "version": 1,
      "nodes": [
        { "id": "inbox", "type": "pool", "resources": { "default": 5 } },
        { "id": "dly", "type": "delay", "activationMode": "automatic" }
      ],
      "connections": [
        { "id": "in", "kind": "resource", "originId": "inbox", "targetId": "dly", "label": "1" }
      ]
    }"#;
    assert_validation_contains(diagram, "delay 'dly' has 0 outbound resource connections");
}

// ---- Uniqueness rejection ----

#[test]
fn rejects_duplicate_node_ids() {
    // Two nodes sharing an id are individually schema-valid (JSON Schema cannot
    // express cross-element uniqueness) but rejected by load's uniqueness check.
    let dup = r#"{
      "version": 1,
      "nodes": [
        { "id": "src", "type": "source", "activationMode": "automatic" },
        { "id": "pool", "type": "pool", "showInChart": true, "resources": { "default": 0 } },
        { "id": "pool", "type": "pool", "resources": { "default": 5 } }
      ],
      "connections": [
        { "id": "c1", "kind": "resource", "originId": "src", "targetId": "pool", "label": "1" }
      ]
    }"#;
    match assert_rejected(dup) {
        EngineError::Validation(v) => {
            assert!(
                v.iter().any(|m| m.contains("duplicate node id 'pool'")),
                "got: {v:?}"
            );
        }
        other => panic!("expected a validation error, got: {other}"),
    }
}

#[test]
fn rejects_duplicate_connection_ids() {
    // Two connections sharing an id are schema-valid but rejected by load.
    let dup = r#"{
      "version": 1,
      "nodes": [
        { "id": "src", "type": "source", "activationMode": "automatic" },
        { "id": "pool", "type": "pool", "showInChart": true, "resources": { "default": 0 } }
      ],
      "connections": [
        { "id": "c1", "kind": "resource", "originId": "src", "targetId": "pool", "label": "1" },
        { "id": "c1", "kind": "resource", "originId": "src", "targetId": "pool", "label": "2" }
      ]
    }"#;
    match assert_rejected(dup) {
        EngineError::Validation(v) => {
            assert!(
                v.iter().any(|m| m.contains("duplicate connection id 'c1'")),
                "got: {v:?}"
            );
        }
        other => panic!("expected a validation error, got: {other}"),
    }
}

// ---- Referential (endpoint) rejections ----

#[test]
fn rejects_dangling_target() {
    let f = GOLDEN.replace(r#""targetId": "pool""#, r#""targetId": "ghost""#);
    match assert_rejected(&f) {
        EngineError::Validation(v) => {
            assert!(
                v.iter().any(|m| m.contains("references no node")),
                "got: {v:?}"
            );
        }
        other => panic!("expected a validation error, got: {other}"),
    }
}

#[test]
fn rejects_dangling_origin() {
    let f = GOLDEN.replace(r#""originId": "src""#, r#""originId": "ghost""#);
    match assert_rejected(&f) {
        EngineError::Validation(v) => {
            assert!(
                v.iter().any(|m| m.contains("references no node")),
                "got: {v:?}"
            );
        }
        other => panic!("expected a validation error, got: {other}"),
    }
}

#[test]
fn rejects_source_to_drain_endpoint() {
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
    match assert_rejected(diagram) {
        EngineError::Validation(v) => assert!(
            v.iter().any(|m| m.contains("not supported in M1")),
            "got: {v:?}"
        ),
        other => panic!("expected a validation error, got: {other}"),
    }
}

#[test]
fn rejects_source_to_pool_all_label() {
    let f = GOLDEN.replace(r#""label": "1" }"#, r#""label": "all" }"#);
    match assert_rejected(&f) {
        EngineError::Validation(v) => assert!(
            v.iter().any(|m| m.contains("only valid for pull")),
            "got: {v:?}"
        ),
        other => panic!("expected a validation error, got: {other}"),
    }
}

#[test]
fn rejects_multiple_outbound_pool_to_drain_connections() {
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
    match assert_rejected(diagram) {
        EngineError::Validation(v) => {
            assert!(v.iter().any(|m| m.contains("at most one")), "got: {v:?}")
        }
        other => panic!("expected a validation error, got: {other}"),
    }
}

#[test]
fn rejects_pool_to_pool_self_loop() {
    // Point originId at the pool in the two-node golden, producing a pool
    // self-loop. Non-self pool-to-pool pulls are valid.
    let f = GOLDEN.replace(r#""originId": "src""#, r#""originId": "pool""#);
    match assert_rejected(&f) {
        EngineError::Validation(v) => {
            assert!(v.iter().any(|m| m.contains("self-loop")), "got: {v:?}");
        }
        other => panic!("expected a validation error, got: {other}"),
    }
}

#[test]
fn loads_pool_to_pool_pull() {
    let diagram = r#"{
      "version": 1,
      "nodes": [
        { "id": "a", "type": "pool", "showInChart": true, "resources": { "default": 3 } },
        { "id": "b", "type": "pool", "showInChart": true, "resources": { "default": 0 }, "capacity": 5 }
      ],
      "connections": [
        { "id": "pull", "kind": "resource", "originId": "a", "targetId": "b", "label": "all" }
      ]
    }"#;
    let d = load(diagram).expect("pool-to-pool pull with all label loads");
    assert_eq!(d.connections[0].label, "all");
}

#[test]
fn rejects_initial_over_capacity() {
    let diagram = r#"{
      "version": 1,
      "nodes": [
        { "id": "pool", "type": "pool", "showInChart": true, "resources": { "default": 4 }, "capacity": 3 }
      ],
      "connections": []
    }"#;
    match assert_rejected(diagram) {
        EngineError::Validation(v) => assert!(
            v.iter().any(|m| m.contains("exceeds capacity")),
            "got: {v:?}"
        ),
        other => panic!("expected a validation error, got: {other}"),
    }
}

#[test]
fn rejects_second_inbound_to_capacity_pool() {
    let diagram = r#"{
      "version": 1,
      "nodes": [
        { "id": "src", "type": "source", "activationMode": "automatic" },
        { "id": "a", "type": "pool", "resources": { "default": 3 } },
        { "id": "b", "type": "pool", "showInChart": true, "resources": { "default": 0 }, "capacity": 5 }
      ],
      "connections": [
        { "id": "fill", "kind": "resource", "originId": "src", "targetId": "b", "label": "1" },
        { "id": "pull", "kind": "resource", "originId": "a", "targetId": "b", "label": "1" }
      ]
    }"#;
    match assert_rejected(diagram) {
        EngineError::Validation(v) => assert!(
            v.iter().any(|m| m.contains("inbound resource connections")),
            "got: {v:?}"
        ),
        other => panic!("expected a validation error, got: {other}"),
    }
}

#[test]
fn rejects_target_that_is_not_a_pool() {
    // Point targetId at the source, producing an unsupported source-to-source pair.
    let f = GOLDEN.replace(r#""targetId": "pool""#, r#""targetId": "src""#);
    match assert_rejected(&f) {
        EngineError::Validation(v) => {
            assert!(
                v.iter().any(|m| m.contains("not supported in M1")),
                "got: {v:?}"
            );
        }
        other => panic!("expected a validation error, got: {other}"),
    }
}
