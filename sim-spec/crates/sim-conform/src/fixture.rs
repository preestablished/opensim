//! Fixture and diagram serde model.
//!
//! The `serde` types that deserialize a fixture JSON file —
//! `{ name, description, diagram, run, expect }` — with the closed-object
//! (`deny_unknown_fields`) rules from `docs/fixture-format.md`, plus the diagram
//! object model from `docs/contract-m1.md` §3.
//!
//! Ownership: authored by sim-spec-25n (first consumer — `validate` must
//! deserialize fixtures). The adapter interface (sim-spec-qpi), reference
//! adapter (sim-spec-zkg), and conform (sim-spec-kkq) consume these types. The
//! diagram object's *well-formedness* is owned by `schema/diagram.schema.json`
//! (run by the `schema` module); this model is intentionally lenient about the
//! diagram structure (the schema is validated first) and strict only about the
//! fixture wrapper, which the JSON Schema does not cover.

// Shared serde contract model: several fields (connection `kind`/`label`, node
// `label`/`activationMode`, diagram `id`/`name`) are deserialized for
// completeness and consumed by downstream tasks (sim-spec-qpi/zkg/kkq) rather
// than by `validate`. Allow them to be unread in this crate for now.
#![allow(dead_code)]

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// A fixture file: an input diagram, run parameters, and the expected output.
/// The wrapper and its `run`/`expect` sub-objects are closed (unknown keys are a
/// violation), matching the diagram schema's `additionalProperties: false`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Fixture {
    pub name: String,
    pub description: String,
    pub diagram: Diagram,
    pub run: Run,
    pub expect: Expect,
}

/// Run parameters. Serializable so the same type forms the `run` block of the
/// engine-adapter input (see `adapter`). `iterations` is fixture-only for
/// `mode == "multiple"` and is skipped when the batch driver sends ordinary
/// quick runs across the frozen adapter boundary.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Run {
    pub mode: String,
    pub seed: u64,
    pub steps: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub iterations: Option<u64>,
}

/// Expected output. Values are kept as raw JSON so the "non-negative integer"
/// rule is enforced (with a clear message) by `validate` rather than masked by a
/// deserialization error.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Expect {
    #[serde(default)]
    pub series: Option<BTreeMap<String, Vec<Value>>>,
    #[serde(default)]
    pub batch: Option<Batch>,
    #[serde(
        rename = "endConditionId",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub end_condition_id: Option<String>,
}

/// Expected multiple-run matrix and per-step statistics.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Batch {
    pub iterations: u64,
    pub series: BTreeMap<String, Vec<Vec<Value>>>,
    pub stats: BTreeMap<String, BatchStats>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BatchStats {
    pub min: Vec<Value>,
    pub max: Vec<Value>,
    pub sum: Vec<Value>,
    pub mean: Vec<Value>,
    pub median: Vec<Value>,
    pub std: Vec<Value>,
}

/// The diagram. Structural well-formedness is owned by the JSON Schema; this
/// model gives typed access for the referential and self-consistency checks.
#[derive(Debug, Deserialize)]
pub struct Diagram {
    pub version: i64,
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(rename = "defaultDie", default)]
    pub default_die: Option<i64>,
    pub nodes: Vec<Node>,
    pub connections: Vec<Connection>,
}

/// An M1 node, discriminated by `type`.
#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Node {
    Source(SourceNode),
    Pool(PoolNode),
    Drain(DrainNode),
    Converter(ConverterNode),
    Delay(DelayNode),
    #[serde(rename = "endCondition")]
    EndCondition(EndConditionNode),
    Register(RegisterNode),
}

#[derive(Debug, Deserialize)]
pub struct SourceNode {
    pub id: String,
    #[serde(default)]
    pub label: Option<String>,
    #[serde(rename = "activationMode", default)]
    pub activation_mode: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct PoolNode {
    pub id: String,
    #[serde(default)]
    pub label: Option<String>,
    #[serde(rename = "showInChart", default)]
    pub show_in_chart: bool,
    pub resources: BTreeMap<String, i64>,
    #[serde(default)]
    pub capacity: Option<i64>,
    #[serde(rename = "overflowAction", default)]
    pub overflow_action: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct DrainNode {
    pub id: String,
    #[serde(default)]
    pub label: Option<String>,
    #[serde(rename = "activationMode", default)]
    pub activation_mode: Option<String>,
    #[serde(rename = "showInChart", default)]
    pub show_in_chart: bool,
}

#[derive(Debug, Deserialize)]
pub struct ConverterNode {
    pub id: String,
    #[serde(default)]
    pub label: Option<String>,
    #[serde(rename = "activationMode", default)]
    pub activation_mode: Option<String>,
    #[serde(rename = "showInChart", default)]
    pub show_in_chart: bool,
}

#[derive(Debug, Deserialize)]
pub struct DelayNode {
    pub id: String,
    #[serde(default)]
    pub label: Option<String>,
    #[serde(rename = "activationMode", default)]
    pub activation_mode: Option<String>,
    #[serde(rename = "showInChart", default)]
    pub show_in_chart: bool,
}

#[derive(Debug, Deserialize)]
pub struct EndConditionNode {
    pub id: String,
    #[serde(default)]
    pub label: Option<String>,
    #[serde(rename = "showInChart", default)]
    pub show_in_chart: bool,
}

#[derive(Debug, Deserialize)]
pub struct RegisterNode {
    pub id: String,
    #[serde(default)]
    pub label: Option<String>,
    pub mode: String,
    pub formula: String,
    #[serde(rename = "showInChart", default)]
    pub show_in_chart: bool,
}

/// A resource connection. M1 endpoint constraints (enforced by `validate`):
/// source-to-pool and pull connections (pool-to-drain or pool-to-pool), with
/// endpoint-sensitive label rules.
#[derive(Debug, Deserialize)]
pub struct Connection {
    pub id: String,
    pub kind: String,
    #[serde(rename = "originId")]
    pub origin_id: String,
    #[serde(rename = "targetId")]
    pub target_id: String,
    pub label: String,
}

impl Node {
    /// The node's id, regardless of type.
    pub fn id(&self) -> &str {
        match self {
            Node::Source(s) => &s.id,
            Node::Pool(p) => &p.id,
            Node::Drain(d) => &d.id,
            Node::Converter(c) => &c.id,
            Node::Delay(d) => &d.id,
            Node::EndCondition(e) => &e.id,
            Node::Register(r) => &r.id,
        }
    }

    /// Whether this node is recorded in the chart series. Pools and passive
    /// registers can be charted in M1.
    pub fn show_in_chart(&self) -> bool {
        match self {
            Node::Source(_) | Node::Drain(_) | Node::Converter(_) | Node::EndCondition(_) => false,
            Node::Pool(p) => p.show_in_chart,
            Node::Delay(d) => d.show_in_chart,
            Node::Register(r) => r.show_in_chart,
        }
    }

    /// The node's initial held-resource count (sum of per-color `resources`),
    /// or `None` for non-holding nodes.
    pub fn initial_count(&self) -> Option<i64> {
        match self {
            Node::Source(_)
            | Node::Drain(_)
            | Node::Converter(_)
            | Node::Delay(_)
            | Node::EndCondition(_)
            | Node::Register(_) => None,
            // Saturating fold never panics on overflow. (The schema admits only
            // the single non-negative `default` key, so multi-key overflow is
            // unreachable for schema-valid input; this is defense in depth.)
            Node::Pool(p) => Some(
                p.resources
                    .values()
                    .copied()
                    .fold(0i64, i64::saturating_add),
            ),
        }
    }
}
