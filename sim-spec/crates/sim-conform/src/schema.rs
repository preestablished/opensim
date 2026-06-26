//! Diagram JSON Schema validation.
//!
//! Validates a diagram (`serde_json::Value`) against `schema/diagram.schema.json`
//! (JSON Schema draft 2020-12). The schema is embedded at compile time so the
//! runner carries the canonical contract and needs no schema file at runtime.
//!
//! The schema enforces structural well-formedness, the field/enum/`const` rules,
//! `additionalProperties: false`, the integer/`all` string flow-rate `label`,
//! and the `showInChart: true`-on-source/drain rejection. The *referential*
//! endpoint constraints (source→pool, pool→drain, and endpoint-sensitive `all`
//! labels by id) are not expressible in pure JSON Schema and are checked by the
//! `validate` module instead.

use serde_json::Value;

/// The canonical M1 diagram schema, embedded from the repo.
const SCHEMA_SRC: &str = include_str!("../../../schema/diagram.schema.json");

/// Build a validator for the embedded schema. Panics only if the *embedded*
/// schema is itself malformed — a build-time invariant, not user input.
pub fn validator() -> jsonschema::Validator {
    let schema: Value =
        serde_json::from_str(SCHEMA_SRC).expect("embedded diagram schema is valid JSON");
    jsonschema::validator_for(&schema).expect("embedded diagram schema compiles")
}

/// Validate `diagram` against the schema, returning one human-readable message
/// per violation (empty when the diagram is schema-valid).
pub fn validate_diagram(diagram: &Value) -> Vec<String> {
    validator()
        .iter_errors(diagram)
        .map(|e| format!("schema: {e} (at {})", e.instance_path()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn drain_shape_with_all_label_is_structurally_valid() {
        let diagram = json!({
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
        });

        assert_eq!(validate_diagram(&diagram), Vec::<String>::new());
    }

    #[test]
    fn drain_rejects_resources_property() {
        let diagram = json!({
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
        });

        assert!(
            validate_diagram(&diagram)
                .iter()
                .any(|msg| msg.contains("schema")),
            "expected schema rejection for resources on drain"
        );
    }

    #[test]
    fn drain_rejects_show_in_chart_true() {
        let diagram = json!({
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
        });

        assert!(
            validate_diagram(&diagram)
                .iter()
                .any(|msg| msg.contains("schema")),
            "expected schema rejection for showInChart:true on drain"
        );
    }
}
