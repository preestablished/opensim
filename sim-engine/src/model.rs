//! The simulation model: the diagram envelope, its nodes and connections, and
//! the [`load`] entry point that turns raw JSON into a validated [`Diagram`].
//!
//! The field names and casing mirror `sim-spec/docs/contract-m1.md` §3 exactly
//! (they are frozen for M1 and cross-referenced by downstream repos). The types
//! are a *typed, closed* representation: every struct uses
//! `#[serde(deny_unknown_fields)]` (the schema's `additionalProperties: false`),
//! and a node is an enum discriminated by `type`, so a `source` carrying
//! `resources` or a `pool` missing `resources` is rejected rather than silently
//! absorbed by an all-optional struct.
//!
//! Well-formedness is enforced in two layers by [`load`]: first JSON Schema
//! validation against the vendored `schema/diagram.schema.json` (see
//! [`crate::validate`]), then deserialization into these types. Both layers are
//! deliberately strict; the schema is the source of truth for value constraints
//! (the `version`/`kind`/`activationMode` consts, the integer-string flow-rate
//! `label` pattern, the closed `resources` object) and the typed model is a
//! second, independent guard.

use serde::{Deserialize, Serialize};

use crate::error::EngineError;
use crate::validate;

/// The diagram envelope: the top-level object the adapter hands to the engine.
///
/// `version` is pinned to `1` for M1 (enforced by the schema's `const`). `id`
/// and `name` are optional and ignored by the M1 step semantic.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Diagram {
    /// Schema/data version; `1` for M1.
    pub version: u32,
    /// Optional diagram id; permitted but ignored by the step semantic.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// Optional human diagram name; ignored by the step semantic.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Optional default die faces used by bare dice labels like `D` or `2D`.
    #[serde(
        rename = "defaultDie",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub default_die: Option<u32>,
    /// All nodes in the diagram.
    pub nodes: Vec<Node>,
    /// All connections in the diagram.
    pub connections: Vec<Connection>,
}

/// An M1 node — exactly one of a `source`, `pool`, `drain`, `converter`,
/// `delay`, `register`, or `endCondition`,
/// discriminated by the `type` tag. Modelling this as an enum (rather than a
/// struct with optional fields) is what makes a malformed combination — e.g. a
/// source with `resources`, or a pool without — unrepresentable / rejected.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Node {
    /// An automatic resource producer (the "tap").
    Source(SourceNode),
    /// A resource accumulator (the "bucket").
    Pool(PoolNode),
    /// An automatic resource sink (the "drain").
    Drain(DrainNode),
    /// An automatic resource converter with one input and one output.
    Converter(ConverterNode),
    /// An automatic temporal buffer with one input and one delayed output.
    Delay(DelayNode),
    /// A passive formula node that exposes an integer value.
    Register(RegisterNode),
    /// A state activator that can terminate a quick run.
    #[serde(rename = "endCondition")]
    EndCondition(EndConditionNode),
}

/// A `source` node. It is `automatic` and push-out only; it carries no
/// `resources` and no value series (`showInChart: true` is rejected on a
/// source).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SourceNode {
    /// Unique node id, referenced by connections.
    pub id: String,
    /// Display name (human-facing); not the flow-rate label.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// How the node is marked automatic. M1 needs only `"automatic"`.
    #[serde(rename = "activationMode")]
    pub activation_mode: ActivationMode,
    /// A source carries no value series. The schema constrains this to `false`
    /// (or omission); the field exists here only so an explicit `false` is not
    /// rejected as an unknown field by `deny_unknown_fields`.
    #[serde(
        rename = "showInChart",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub show_in_chart: Option<bool>,
}

/// A `pool` node. It holds `resources`, may be charted, and may declare a
/// capacity plus overflow behavior.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PoolNode {
    /// Unique node id, referenced by connections.
    pub id: String,
    /// Display name (human-facing).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// Whether the pool's value series is recorded. Defaults to `false`.
    #[serde(rename = "showInChart", default)]
    pub show_in_chart: bool,
    /// Initial held counts, keyed by color id. Closed object; `default` only.
    pub resources: Resources,
    /// Optional maximum held count. Omitted means unlimited.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub capacity: Option<u64>,
    /// Overflow behavior for a capacity-limited pool. Omitted with `capacity`
    /// means block.
    #[serde(
        rename = "overflowAction",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub overflow_action: Option<OverflowAction>,
}

/// A `drain` node. It is `automatic` and pull-in only; it carries no
/// `resources` and no value series (`showInChart: true` is rejected on a
/// drain).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct DrainNode {
    /// Unique node id, referenced by connections.
    pub id: String,
    /// Display name (human-facing).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// How the node is marked automatic. M1 needs only `"automatic"`.
    #[serde(rename = "activationMode")]
    pub activation_mode: ActivationMode,
    /// A drain carries no value series. The schema constrains this to `false`
    /// (or omission); the field exists here only so an explicit `false` is not
    /// rejected as an unknown field by `deny_unknown_fields`.
    #[serde(
        rename = "showInChart",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub show_in_chart: Option<bool>,
}

/// A `converter` node. It is `automatic`, pulls from exactly one pool, produces
/// to exactly one pool, and carries only an internal runtime buffer.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ConverterNode {
    /// Unique node id, referenced by connections.
    pub id: String,
    /// Display name (human-facing).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// How the node is marked automatic. M1 needs only `"automatic"`.
    #[serde(rename = "activationMode")]
    pub activation_mode: ActivationMode,
    /// A converter carries no value series. The schema constrains this to
    /// `false` (or omission); the field exists here only so an explicit `false`
    /// is not rejected as an unknown field by `deny_unknown_fields`.
    #[serde(
        rename = "showInChart",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub show_in_chart: Option<bool>,
}

/// A `delay` node. It is `automatic`, admits from exactly one pool, releases to
/// exactly one pool after the output connection's fixed step count, and carries
/// only an internal runtime buffer.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct DelayNode {
    /// Unique node id, referenced by connections.
    pub id: String,
    /// Display name (human-facing).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// How the node is marked automatic. M1 needs only `"automatic"`.
    #[serde(rename = "activationMode")]
    pub activation_mode: ActivationMode,
    /// Whether the delay's in-process count is recorded.
    #[serde(rename = "showInChart", default)]
    pub show_in_chart: bool,
}

/// A passive `register` node. It computes `formula` over single-letter input
/// bindings at the start of each step and exposes the resulting integer value.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RegisterNode {
    /// Unique node id, referenced by state connections.
    pub id: String,
    /// Display name (human-facing).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// Register mode. M1 supports only `"passive"`.
    pub mode: RegisterMode,
    /// Formula evaluated over input letters.
    pub formula: String,
    /// Whether the register's computed value series is recorded.
    #[serde(rename = "showInChart", default)]
    pub show_in_chart: bool,
}

/// An `endCondition` node. It has exactly one inbound pool/register state
/// activator and carries no resources or value series.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct EndConditionNode {
    /// Unique node id, referenced by state connections.
    pub id: String,
    /// Display name (human-facing).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// An endCondition carries no value series. The schema constrains this to
    /// `false` (or omission); the field exists here only so explicit `false`
    /// is not rejected by `deny_unknown_fields`.
    #[serde(
        rename = "showInChart",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub show_in_chart: Option<bool>,
}

/// The closed `resources` object. M1 has exactly one implicit color, id
/// `"default"`; later color milestones add keys instead of changing the type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Resources {
    /// Non-negative initial count for the implicit `"default"` color.
    pub default: u64,
}

/// How a node is activated.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ActivationMode {
    /// The node fires automatically each executed step.
    Automatic,
    /// The drain fires only when a trigger state connection fires it.
    Passive,
}

/// How a register computes its value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum RegisterMode {
    /// Passive registers are recomputed from input bindings each step.
    Passive,
}

/// How a capacity-limited pool handles incoming units beyond free space.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum OverflowAction {
    /// Refused units stay in the origin pool.
    Block,
    /// Refused units are removed from the origin pool and destroyed.
    Drain,
}

/// A connection's kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ConnectionKind {
    /// Moves integer resource units from origin to target.
    Resource,
    /// Reads origin state to activate a target end condition.
    State,
}

/// A resource connection. The M1 endpoint constraints (`source -> pool`,
/// `pool -> pool`, `pool -> drain`, `pool -> converter`, `converter -> pool`,
/// `pool -> delay`, or `delay -> pool`) are referential and enforced by
/// [`crate::validate`], not by the type system or the schema.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Connection {
    /// Unique connection id.
    pub id: String,
    /// The connection kind; `"resource"` in M1.
    pub kind: ConnectionKind,
    /// Origin node id; must reference a `source`, `pool`, `converter`, or
    /// `delay`.
    #[serde(rename = "originId")]
    pub origin_id: String,
    /// Target node id; must reference a `pool`, `drain`, `converter`, or
    /// `delay`.
    #[serde(rename = "targetId")]
    pub target_id: String,
    /// The flow rate, encoded as either a non-negative-integer JSON string or
    /// the literal `"all"`. It is parsed by the flow bead via `sim-expression`;
    /// this bead keeps it as the raw string to reserve that seam.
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
            Node::Register(r) => &r.id,
            Node::EndCondition(e) => &e.id,
        }
    }

    /// Whether this node is a `source`.
    pub fn is_source(&self) -> bool {
        matches!(self, Node::Source(_))
    }

    /// Whether this node is a `pool`.
    pub fn is_pool(&self) -> bool {
        matches!(self, Node::Pool(_))
    }

    /// Whether this node is a `drain`.
    pub fn is_drain(&self) -> bool {
        matches!(self, Node::Drain(_))
    }

    /// Whether this node is an automatic drain.
    pub fn is_automatic_drain(&self) -> bool {
        matches!(
            self,
            Node::Drain(DrainNode {
                activation_mode: ActivationMode::Automatic,
                ..
            })
        )
    }

    /// Whether this node is a passive drain.
    pub fn is_passive_drain(&self) -> bool {
        matches!(
            self,
            Node::Drain(DrainNode {
                activation_mode: ActivationMode::Passive,
                ..
            })
        )
    }

    /// Whether this node is a `converter`.
    pub fn is_converter(&self) -> bool {
        matches!(self, Node::Converter(_))
    }

    /// Whether this node is a `delay`.
    pub fn is_delay(&self) -> bool {
        matches!(self, Node::Delay(_))
    }

    /// Whether this node is a `register`.
    pub fn is_register(&self) -> bool {
        matches!(self, Node::Register(_))
    }

    /// Whether this node is an `endCondition`.
    pub fn is_end_condition(&self) -> bool {
        matches!(self, Node::EndCondition(_))
    }

    /// Whether this node's value series is recorded. Pools and passive
    /// registers can be charted in M1.
    pub fn show_in_chart(&self) -> bool {
        match self {
            Node::Source(_) => false,
            Node::Pool(p) => p.show_in_chart,
            Node::Drain(_) => false,
            Node::Converter(_) => false,
            Node::Delay(d) => d.show_in_chart,
            Node::Register(r) => r.show_in_chart,
            Node::EndCondition(_) => false,
        }
    }

    /// The node's initial held-resource count (the pool's value at step 0), or
    /// `None` for a source (which holds nothing).
    pub fn initial_count(&self) -> Option<u64> {
        match self {
            Node::Source(_) => None,
            Node::Pool(p) => Some(p.resources.default),
            Node::Drain(_) => None,
            Node::Converter(_) => None,
            Node::Delay(_) => None,
            Node::Register(_) => None,
            Node::EndCondition(_) => None,
        }
    }
}

/// Load a diagram from its JSON text, fully validated and ready to run.
///
/// The input is the diagram object (the adapter extracts it from the
/// `{ diagram, run }` envelope before calling this). This is a thin wrapper that
/// parses the text and delegates to [`load_value`]; callers that already hold a
/// parsed [`serde_json::Value`] (e.g. the adapter, which splits `diagram` from
/// `run`) should call [`load_value`] directly to avoid a re-stringify round trip.
///
/// See [`load_value`] for the ordered validation layers.
pub fn load(json: &str) -> Result<Diagram, EngineError> {
    // Parse the text into a generic value, then validate it (rejects malformed
    // JSON before any schema work).
    load_value(serde_json::from_str(json)?)
}

/// Validate an already-parsed diagram value and deserialize it into a [`Diagram`].
///
/// Validation runs in three ordered layers, returning the first layer's failures:
///
/// 1. **Schema** validation against the vendored `diagram.schema.json` (rejects
///    unknown node types, fractional/negative resources, numeric or
///    badly-formatted flow-rate labels, a source, converter, or delay carrying
///    `resources`, a pool missing `resources`, `activationMode` on a pool,
///    `showInChart: true` on a source/drain/converter, and any unknown
///    property).
/// 2. **Typed deserialization** into [`Diagram`] (a second, independent guard).
/// 3. **Referential** rules JSON Schema cannot express: node ids and connection
///    ids are each unique; resource, activator, node-modifier, and
///    label-modifier endpoint pairs are supported; `"all"` is valid only on
///    non-converter/non-delay pulls; each pool has at most one outbound pull
///    connection; each converter and delay has exactly one inbound and one
///    outbound resource connection; capacity pools start at or below capacity
///    and have at most one inbound resource connection; modifier diagrams
///    require node/connection id disjointness; modifier chaining is rejected;
///    and label modifiers may target only fixed-integer resource labels with
///    integer modifier labels.
pub fn load_value(value: serde_json::Value) -> Result<Diagram, EngineError> {
    // Layer 1: JSON Schema validation (the primary structural gate).
    validate::validate_schema(&value)?;

    // Layer 2: typed deserialization. The schema has already accepted the
    // structure, so a failure here is an over-range integer or a strictness the
    // schema does not cover; surface it as a parse error.
    let diagram: Diagram = serde_json::from_value(value)?;

    // Layer 3: referential rules. Unique ids first — endpoint resolution and the
    // engine's id-keyed state are ambiguous if ids repeat.
    validate::check_unique_node_ids(&diagram)?;
    validate::check_unique_connection_ids(&diagram)?;
    validate::check_endpoints(&diagram)?;

    Ok(diagram)
}
