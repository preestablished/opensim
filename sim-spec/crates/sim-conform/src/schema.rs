//! Diagram JSON Schema validation.
//!
//! Validates a diagram (`serde_json::Value`) against `schema/diagram.schema.json`
//! (JSON Schema draft 2020-12). The schema is embedded at compile time so the
//! runner carries the canonical contract and needs no schema file at runtime.
//!
//! The schema enforces structural well-formedness, the field/enum/`const` rules,
//! `additionalProperties: false`, the integer-syntax string flow-rate `label`,
//! and the `showInChart: true`-on-source rejection. The *referential* endpoint
//! constraint (originId→source, targetId→pool by id) is not expressible in pure
//! JSON Schema and is checked by the `validate` module instead.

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
