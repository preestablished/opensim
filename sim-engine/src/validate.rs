//! Diagram validation: JSON Schema plus the referential endpoint rules.
//!
//! Three checks live here, run in order by [`crate::model::load`]:
//!
//! 1. [`validate_schema`] validates a raw `serde_json::Value` against the
//!    vendored `schema/diagram.schema.json` (JSON Schema draft 2020-12). The
//!    schema enforces structural well-formedness, the `const`/enum values,
//!    `additionalProperties: false` at every level, the integer-syntax string
//!    flow-rate `label`, and the `showInChart: true`-on-source rejection.
//! 2. [`check_unique_node_ids`] / [`check_unique_connection_ids`] enforce that
//!    node and connection ids are unique — JSON Schema cannot express
//!    cross-element uniqueness.
//! 3. [`check_endpoints`] enforces the M1 referential constraint that pure JSON
//!    Schema cannot express: every connection's `originId` references an
//!    existing `source` and its `targetId` an existing `pool`.
//!
//! ## Vendored schema
//!
//! The schema is **vendored** (a copy of `sim-spec/schema/diagram.schema.json`)
//! and embedded at compile time, so this crate stays standalone — it does not
//! `include_str!` across `../sim-spec`. The copy tracks sim-spec and must be
//! updated in lockstep when the contract changes. `default-features = false` on
//! the `jsonschema` dependency drops remote `$ref` resolution and TLS: every
//! `$ref` in the schema is an internal `#/$defs` pointer, so validation is fully
//! offline.

use std::collections::BTreeSet;

use serde_json::Value;

use crate::error::EngineError;
use crate::model::Diagram;

/// The canonical M1 diagram schema, vendored from sim-spec and embedded at
/// compile time (see the module docs on lockstep updates).
const SCHEMA_SRC: &str = include_str!("../schema/diagram.schema.json");

/// Validate a raw diagram value against the embedded JSON Schema.
///
/// Returns `Err(EngineError::Schema)` with one message per violation, or `Ok`
/// when the value is schema-valid. Panics only if the *embedded* schema is
/// itself malformed — a build-time invariant, never user input.
pub fn validate_schema(diagram: &Value) -> Result<(), EngineError> {
    let schema: Value =
        serde_json::from_str(SCHEMA_SRC).expect("embedded diagram schema is valid JSON");
    let validator = jsonschema::validator_for(&schema).expect("embedded diagram schema compiles");

    let violations: Vec<String> = validator
        .iter_errors(diagram)
        .map(|e| format!("{e} (at {})", e.instance_path()))
        .collect();

    if violations.is_empty() {
        Ok(())
    } else {
        Err(EngineError::Schema(violations))
    }
}

/// Enforce the M1 endpoint constraints: each connection's `originId` must
/// reference an existing `source` and its `targetId` an existing `pool`.
///
/// Collects every violation (rather than failing on the first) so a malformed
/// diagram reports all its endpoint problems at once.
pub fn check_endpoints(diagram: &Diagram) -> Result<(), EngineError> {
    let mut violations = Vec::new();

    for c in &diagram.connections {
        match diagram.nodes.iter().find(|n| n.id() == c.origin_id) {
            None => violations.push(format!(
                "connection {}: originId '{}' references no node",
                c.id, c.origin_id
            )),
            Some(n) if !n.is_source() => violations.push(format!(
                "connection {}: originId '{}' must reference a source",
                c.id, c.origin_id
            )),
            Some(_) => {}
        }
        match diagram.nodes.iter().find(|n| n.id() == c.target_id) {
            None => violations.push(format!(
                "connection {}: targetId '{}' references no node",
                c.id, c.target_id
            )),
            Some(n) if !n.is_pool() => violations.push(format!(
                "connection {}: targetId '{}' must reference a pool",
                c.id, c.target_id
            )),
            Some(_) => {}
        }
    }

    if violations.is_empty() {
        Ok(())
    } else {
        Err(EngineError::Validation(violations))
    }
}

/// Enforce that every node id is unique.
///
/// JSON Schema cannot express cross-element uniqueness, so a diagram with two
/// nodes sharing an id is schema-valid. A duplicate id is nonetheless malformed:
/// connections resolve their endpoints by id, and the engine keys node state and
/// the recorded series by id, so a duplicate makes "which node?" ambiguous (the
/// last-declared node silently wins). Rejecting it here closes that gap for every
/// consumer up front. Each duplicated id is reported once.
pub fn check_unique_node_ids(diagram: &Diagram) -> Result<(), EngineError> {
    let mut seen = BTreeSet::new();
    let mut duplicates = BTreeSet::new();
    for node in &diagram.nodes {
        if !seen.insert(node.id()) {
            duplicates.insert(node.id());
        }
    }

    if duplicates.is_empty() {
        Ok(())
    } else {
        Err(EngineError::Validation(
            duplicates
                .iter()
                .map(|id| format!("duplicate node id '{id}'"))
                .collect(),
        ))
    }
}

/// Enforce that every connection id is unique.
///
/// As with node ids, JSON Schema cannot express this. Duplicate connection ids
/// are low-impact in M1 (the engine iterates connections positionally rather
/// than resolving them by id), but rejecting them keeps the contract honest and
/// forward-compatible for any future feature that references a connection by id.
/// Each duplicated id is reported once.
pub fn check_unique_connection_ids(diagram: &Diagram) -> Result<(), EngineError> {
    let mut seen = BTreeSet::new();
    let mut duplicates = BTreeSet::new();
    for connection in &diagram.connections {
        if !seen.insert(connection.id.as_str()) {
            duplicates.insert(connection.id.as_str());
        }
    }

    if duplicates.is_empty() {
        Ok(())
    } else {
        Err(EngineError::Validation(
            duplicates
                .iter()
                .map(|id| format!("duplicate connection id '{id}'"))
                .collect(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Connection, ConnectionKind, Node, PoolNode, Resources, SourceNode};

    fn conn(id: &str) -> Connection {
        Connection {
            id: id.to_string(),
            kind: ConnectionKind::Resource,
            origin_id: "src".to_string(),
            target_id: "pool".to_string(),
            label: "1".to_string(),
        }
    }

    fn diagram_with_conns(connections: Vec<Connection>) -> Diagram {
        Diagram {
            version: 1,
            id: None,
            name: None,
            nodes: Vec::new(),
            connections,
        }
    }

    fn source(id: &str) -> Node {
        Node::Source(SourceNode {
            id: id.to_string(),
            label: None,
            activation_mode: crate::model::ActivationMode::Automatic,
            show_in_chart: None,
        })
    }

    fn pool(id: &str) -> Node {
        Node::Pool(PoolNode {
            id: id.to_string(),
            label: None,
            show_in_chart: false,
            resources: Resources { default: 0 },
        })
    }

    fn diagram(nodes: Vec<Node>) -> Diagram {
        Diagram {
            version: 1,
            id: None,
            name: None,
            nodes,
            connections: Vec::new(),
        }
    }

    #[test]
    fn unique_ids_pass() {
        assert!(check_unique_node_ids(&diagram(vec![source("a"), pool("b")])).is_ok());
    }

    #[test]
    fn duplicate_id_is_rejected_once() {
        let d = diagram(vec![source("a"), pool("a"), pool("a")]);
        match check_unique_node_ids(&d) {
            Err(EngineError::Validation(v)) => {
                assert_eq!(v.len(), 1, "each duplicated id reported once: {v:?}");
                assert!(v[0].contains("duplicate node id 'a'"), "got: {v:?}");
            }
            other => panic!("expected Validation, got: {other:?}"),
        }
    }

    #[test]
    fn unique_connection_ids_pass() {
        assert!(
            check_unique_connection_ids(&diagram_with_conns(vec![conn("c1"), conn("c2")])).is_ok()
        );
    }

    #[test]
    fn duplicate_connection_id_is_rejected_once() {
        let d = diagram_with_conns(vec![conn("c1"), conn("c1"), conn("c1")]);
        match check_unique_connection_ids(&d) {
            Err(EngineError::Validation(v)) => {
                assert_eq!(v.len(), 1, "each duplicated id reported once: {v:?}");
                assert!(v[0].contains("duplicate connection id 'c1'"), "got: {v:?}");
            }
            other => panic!("expected Validation, got: {other:?}"),
        }
    }

    #[test]
    fn multiple_distinct_duplicate_connection_ids_each_reported() {
        let d = diagram_with_conns(vec![
            conn("c1"),
            conn("c1"),
            conn("c2"),
            conn("c2"),
            conn("c3"),
        ]);
        match check_unique_connection_ids(&d) {
            Err(EngineError::Validation(v)) => assert_eq!(v.len(), 2, "c1 and c2: {v:?}"),
            other => panic!("expected Validation, got: {other:?}"),
        }
    }

    #[test]
    fn multiple_distinct_duplicates_each_reported() {
        let d = diagram(vec![pool("a"), pool("a"), pool("b"), pool("b"), pool("c")]);
        match check_unique_node_ids(&d) {
            Err(EngineError::Validation(v)) => assert_eq!(v.len(), 2, "a and b: {v:?}"),
            other => panic!("expected Validation, got: {other:?}"),
        }
    }
}
