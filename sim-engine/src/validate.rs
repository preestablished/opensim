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
//! 3. [`check_endpoints`] enforces the M1 referential constraints that pure JSON
//!    Schema cannot express: resource endpoint pairs, state activator endpoint
//!    pairs, register input/output rules, node and label modifier endpoint
//!    pairs, `"all"` placement, bare dice `defaultDie` requirements, self-loop
//!    rejection, capacity constraints, converter arity, end-condition arity,
//!    modifier-only node/connection id disjointness, no modifier chaining, and
//!    fixed-integer-only label-modifier targets.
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

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;
use sim_expression::Environment;

use crate::error::EngineError;
use crate::model::{ConnectionKind, Diagram};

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

/// Enforce the M1 endpoint constraints: each resource connection must be
/// `source -> pool`, `pool -> pool`, `pool -> drain`, `pool -> converter`,
/// `converter -> pool`, `pool -> delay`, or `delay -> pool`; each state
/// connection must be a pool/register-origin activator targeting a source,
/// drain, or endCondition, a pool-to-register input binding, a node modifier
/// (`pool -> pool`), or a label modifier (`pool -> resource connection`);
/// `"all"` is valid only for non-converter pull connections; bare dice labels
/// require `defaultDie`; self-loops are rejected; capacity pools must start
/// within capacity and have at most one inbound resource connection; each pool
/// can have at most one outbound pull resource connection; each converter and
/// delay has exactly one inbound and one outbound resource connection; modifier diagrams
/// require node ids and connection ids to be disjoint; modifier chaining is not
/// supported; and label modifiers may target only fixed-integer resource labels
/// with integer modifier labels.
///
/// Collects every violation (rather than failing on the first) so a malformed
/// diagram reports all its endpoint problems at once.
pub fn check_endpoints(diagram: &Diagram) -> Result<(), EngineError> {
    let mut violations = Vec::new();
    let mut outbound_pulls = BTreeMap::<&str, usize>::new();
    let mut capacity_pool_inbound = BTreeMap::<&str, usize>::new();
    let mut converter_inbound = BTreeMap::<&str, usize>::new();
    let mut converter_outbound = BTreeMap::<&str, usize>::new();
    let mut delay_inbound = BTreeMap::<&str, usize>::new();
    let mut delay_outbound = BTreeMap::<&str, usize>::new();
    let mut passive_drain_inbound = BTreeMap::<String, usize>::new();
    let mut trigger_targets = BTreeMap::<String, usize>::new();
    let mut activator_targets = BTreeMap::<String, usize>::new();
    let mut end_condition_inbound = BTreeMap::<String, usize>::new();
    let mut end_condition_other = BTreeMap::<&str, usize>::new();
    let mut register_inputs = BTreeMap::<String, BTreeMap<char, String>>::new();
    let mut register_outputs = BTreeMap::<String, usize>::new();
    let mut modifier_seen = false;
    let mut node_modifier_targets = BTreeSet::<String>::new();
    let mut modifier_connection_origins = BTreeMap::<String, String>::new();

    for node in &diagram.nodes {
        match node {
            crate::model::Node::Pool(pool) => {
                if let Some(capacity) = pool.capacity {
                    if pool.resources.default > capacity {
                        violations.push(format!(
                            "pool '{}': initial resources.default {} exceeds capacity {}",
                            pool.id, pool.resources.default, capacity
                        ));
                    }
                }
            }
            crate::model::Node::Converter(converter) => {
                converter_inbound.entry(converter.id.as_str()).or_default();
                converter_outbound.entry(converter.id.as_str()).or_default();
            }
            crate::model::Node::Delay(delay) => {
                delay_inbound.entry(delay.id.as_str()).or_default();
                delay_outbound.entry(delay.id.as_str()).or_default();
            }
            crate::model::Node::EndCondition(end_condition) => {
                end_condition_inbound
                    .entry(end_condition.id.clone())
                    .or_default();
                end_condition_other
                    .entry(end_condition.id.as_str())
                    .or_default();
            }
            crate::model::Node::Register(register) => {
                register_inputs.entry(register.id.clone()).or_default();
                register_outputs.entry(register.id.clone()).or_default();
            }
            crate::model::Node::Drain(drain) => {
                if drain.activation_mode == crate::model::ActivationMode::Passive {
                    passive_drain_inbound.entry(drain.id.clone()).or_default();
                    trigger_targets.entry(drain.id.clone()).or_default();
                    activator_targets.entry(drain.id.clone()).or_default();
                }
            }
            crate::model::Node::Source(_) => {}
        }
    }

    for c in &diagram.connections {
        if c.kind == ConnectionKind::Resource
            && diagram.default_die.is_none()
            && dice_label_without_explicit_faces(&c.label)
        {
            violations.push(format!(
                "connection {}: bare dice label {:?} requires diagram.defaultDie",
                c.id, c.label
            ));
        }

        let origin = diagram.nodes.iter().find(|n| n.id() == c.origin_id);
        let target = diagram.nodes.iter().find(|n| n.id() == c.target_id);

        if c.kind == ConnectionKind::State {
            match classify_state_connection(diagram, c) {
                Ok(StateConnectionClassification::ConditionActivator {
                    origin_node_id,
                    target_node_id,
                    ..
                }) => {
                    *activator_targets.entry(target_node_id.clone()).or_default() += 1;
                    if origin.is_some_and(|node| node.is_register()) {
                        *register_outputs.entry(origin_node_id).or_default() += 1;
                    }
                    if target.is_some_and(|node| node.is_end_condition()) {
                        *end_condition_inbound.entry(target_node_id).or_default() += 1;
                    }
                }
                Ok(StateConnectionClassification::RegisterInput {
                    origin_pool_id,
                    target_register_id,
                    letter,
                }) => {
                    let inputs = register_inputs
                        .entry(target_register_id.clone())
                        .or_default();
                    if let Some(previous_origin) = inputs.insert(letter, origin_pool_id.clone()) {
                        violations.push(format!(
                            "register '{target_register_id}' has duplicate input letter '{letter}' from pools '{previous_origin}' and '{origin_pool_id}'"
                        ));
                    }
                }
                Ok(StateConnectionClassification::Trigger {
                    origin_pool_id,
                    target_drain_id,
                    ..
                }) => {
                    *trigger_targets.entry(target_drain_id.clone()).or_default() += 1;
                    if !target.is_some_and(|node| node.is_passive_drain()) {
                        violations.push(format!(
                            "connection {}: trigger target '{}' must be a passive drain",
                            c.id, c.target_id
                        ));
                    }
                    let inbound_origin_pulls: Vec<_> = diagram
                        .connections
                        .iter()
                        .filter(|candidate| {
                            candidate.kind == ConnectionKind::Resource
                                && candidate.target_id == origin_pool_id
                                && endpoint_pair_is_pool_to_pool(diagram, candidate)
                        })
                        .collect();
                    if inbound_origin_pulls.len() != 1 {
                        violations.push(format!(
                            "connection {}: trigger origin pool '{}' must have exactly one inbound pool-to-pool pull resource connection",
                            c.id, origin_pool_id
                        ));
                    } else if !fixed_integer_flow_label(&inbound_origin_pulls[0].label) {
                        violations.push(format!(
                            "connection {}: trigger origin input '{}' must have a fixed integer resource label",
                            c.id, inbound_origin_pulls[0].id
                        ));
                    }
                }
                Ok(StateConnectionClassification::NodeModifier { target_pool_id, .. }) => {
                    modifier_seen = true;
                    modifier_connection_origins.insert(c.id.clone(), c.origin_id.clone());
                    node_modifier_targets.insert(target_pool_id);
                }
                Ok(StateConnectionClassification::LabelModifier {
                    target_connection_id,
                    ..
                }) => {
                    modifier_seen = true;
                    modifier_connection_origins.insert(c.id.clone(), c.origin_id.clone());
                    let target_connection = diagram
                        .connections
                        .iter()
                        .find(|candidate| candidate.id == target_connection_id)
                        .expect("classifier resolved target resource connection");
                    if !fixed_integer_flow_label(&target_connection.label) {
                        violations.push(format!(
                            "connection {}: label modifier target '{}' must have a fixed integer resource label",
                            c.id, target_connection.id
                        ));
                    }
                    match crate::modifier::resolve_modifier(&c.label) {
                        Ok(modifier) if modifier.denominator == 1 => {}
                        Ok(_) => violations.push(format!(
                            "connection {}: label modifier {:?} must be an integer modifier",
                            c.id, c.label
                        )),
                        Err(err) => violations.push(format!(
                            "connection {}: modifier label {:?} is not resolvable: {err}",
                            c.id, c.label
                        )),
                    }
                }
                Err(message) => violations.push(message),
            }
            continue;
        }

        if c.kind == ConnectionKind::Resource && crate::trigger::resolve_trigger(&c.label).is_ok() {
            violations.push(format!(
                "connection {}: trigger label {:?} is valid only on state connections",
                c.id, c.label
            ));
        }

        if c.kind == ConnectionKind::Resource
            && c.label == "all"
            && (origin.is_some_and(|node| node.is_converter())
                || target.is_some_and(|node| node.is_converter()))
        {
            violations.push(format!(
                "connection {}: label \"all\" is not valid on converter connections",
                c.id
            ));
        }

        match (origin, target) {
            (None, _) => violations.push(format!(
                "connection {}: originId '{}' references no node",
                c.id, c.origin_id
            )),
            (_, None) => violations.push(format!(
                "connection {}: targetId '{}' references no node",
                c.id, c.target_id
            )),
            (Some(_), Some(_)) if c.origin_id == c.target_id => violations.push(format!(
                "connection {}: self-loop '{}' -> '{}' is not supported in M1",
                c.id, c.origin_id, c.target_id
            )),
            (Some(origin), Some(target))
                if c.kind == ConnectionKind::Resource
                    && (origin.is_end_condition() || target.is_end_condition()) =>
            {
                if origin.is_end_condition() {
                    *end_condition_other.entry(c.origin_id.as_str()).or_default() += 1;
                }
                if target.is_end_condition() {
                    *end_condition_other.entry(c.target_id.as_str()).or_default() += 1;
                }
                violations.push(format!(
                    "connection {}: endCondition nodes cannot be resource endpoints",
                    c.id
                ));
            }
            (Some(origin), Some(target))
                if c.kind == ConnectionKind::Resource && origin.is_source() && target.is_pool() =>
            {
                if c.label == "all" {
                    violations.push(format!(
                        "connection {}: label \"all\" is only valid for pull connections",
                        c.id
                    ));
                }
                if target_capacity(diagram, c.target_id.as_str()).is_some() {
                    *capacity_pool_inbound
                        .entry(c.target_id.as_str())
                        .or_default() += 1;
                }
            }
            (Some(origin), Some(target))
                if c.kind == ConnectionKind::Resource && origin.is_pool() && target.is_drain() =>
            {
                *outbound_pulls.entry(c.origin_id.as_str()).or_default() += 1;
                if target.is_passive_drain() {
                    *passive_drain_inbound
                        .entry(c.target_id.clone())
                        .or_default() += 1;
                }
            }
            (Some(origin), Some(target))
                if c.kind == ConnectionKind::Resource
                    && origin.is_pool()
                    && target.is_converter() =>
            {
                *outbound_pulls.entry(c.origin_id.as_str()).or_default() += 1;
                *converter_inbound.entry(c.target_id.as_str()).or_default() += 1;
            }
            (Some(origin), Some(target))
                if c.kind == ConnectionKind::Resource && origin.is_pool() && target.is_delay() =>
            {
                *outbound_pulls.entry(c.origin_id.as_str()).or_default() += 1;
                *delay_inbound.entry(c.target_id.as_str()).or_default() += 1;
                if !fixed_integer_flow_label(&c.label) {
                    violations.push(format!(
                        "connection {}: delay input label {:?} must be a fixed integer",
                        c.id, c.label
                    ));
                }
            }
            (Some(origin), Some(target))
                if c.kind == ConnectionKind::Resource && origin.is_pool() && target.is_pool() =>
            {
                *outbound_pulls.entry(c.origin_id.as_str()).or_default() += 1;
                if target_capacity(diagram, c.target_id.as_str()).is_some() {
                    *capacity_pool_inbound
                        .entry(c.target_id.as_str())
                        .or_default() += 1;
                }
            }
            (Some(origin), Some(target))
                if c.kind == ConnectionKind::Resource
                    && origin.is_converter()
                    && target.is_pool() =>
            {
                *converter_outbound.entry(c.origin_id.as_str()).or_default() += 1;
                if target_capacity(diagram, c.target_id.as_str()).is_some() {
                    *capacity_pool_inbound
                        .entry(c.target_id.as_str())
                        .or_default() += 1;
                }
            }
            (Some(origin), Some(target))
                if c.kind == ConnectionKind::Resource && origin.is_delay() && target.is_pool() =>
            {
                *delay_outbound.entry(c.origin_id.as_str()).or_default() += 1;
                if target_capacity(diagram, c.target_id.as_str()).is_some() {
                    *capacity_pool_inbound
                        .entry(c.target_id.as_str())
                        .or_default() += 1;
                }
                if !fixed_integer_flow_label(&c.label) {
                    violations.push(format!(
                        "connection {}: delay output steps label {:?} must be a fixed integer",
                        c.id, c.label
                    ));
                } else if c.label == "0" {
                    violations.push(format!(
                        "connection {}: delay output steps must be positive",
                        c.id
                    ));
                }
            }
            (Some(_), Some(_)) => violations.push(format!(
                "connection {}: endpoint pair '{} -> {}' is not supported in M1",
                c.id, c.origin_id, c.target_id
            )),
        }
    }

    if modifier_seen {
        let node_ids = diagram
            .nodes
            .iter()
            .map(|node| node.id())
            .collect::<BTreeSet<_>>();
        let connection_ids = diagram
            .connections
            .iter()
            .map(|connection| connection.id.as_str())
            .collect::<BTreeSet<_>>();
        for id in node_ids.intersection(&connection_ids) {
            violations.push(format!(
                "modifier diagram has ambiguous id '{id}' used by both a node and a connection"
            ));
        }
    }

    for c in &diagram.connections {
        if modifier_connection_origins
            .get(&c.id)
            .is_some_and(|origin_id| node_modifier_targets.contains(origin_id))
        {
            violations.push(format!(
                "connection {}: modifier chaining is not supported in M1",
                c.id
            ));
        }
    }

    for (pool_id, count) in outbound_pulls {
        if count > 1 {
            violations.push(format!(
                "pool '{pool_id}' has {count} outbound pull resource connections; at most one is allowed"
            ));
        }
    }

    for (pool_id, count) in capacity_pool_inbound {
        if count > 1 {
            violations.push(format!(
                "capacity pool '{pool_id}' has {count} inbound resource connections; at most one is allowed"
            ));
        }
    }

    for (converter_id, count) in converter_inbound {
        if count != 1 {
            violations.push(format!(
                "converter '{converter_id}' has {count} inbound resource connections; exactly one is required"
            ));
        }
    }

    for (converter_id, count) in converter_outbound {
        if count != 1 {
            violations.push(format!(
                "converter '{converter_id}' has {count} outbound resource connections; exactly one is required"
            ));
        }
    }

    for (delay_id, count) in delay_inbound {
        if count != 1 {
            violations.push(format!(
                "delay '{delay_id}' has {count} inbound resource connections; exactly one is required"
            ));
        }
    }

    for (delay_id, count) in delay_outbound {
        if count != 1 {
            violations.push(format!(
                "delay '{delay_id}' has {count} outbound resource connections; exactly one is required"
            ));
        }
    }

    for (drain_id, count) in passive_drain_inbound {
        if count != 1 {
            violations.push(format!(
                "passive drain '{drain_id}' has {count} inbound pool-to-drain resource connections; exactly one is required"
            ));
        }
    }

    for node in &diagram.nodes {
        if node.is_passive_drain() {
            let trigger_count = trigger_targets.get(node.id()).copied().unwrap_or(0);
            if trigger_count != 1 {
                violations.push(format!(
                    "passive drain '{}' has {trigger_count} trigger state connections; exactly one is required",
                    node.id()
                ));
            }
            let activator_count = activator_targets.get(node.id()).copied().unwrap_or(0);
            if activator_count > 0 {
                violations.push(format!(
                    "passive drain '{}' has {activator_count} activator state connections; passive drains are trigger-only",
                    node.id()
                ));
            }
        }
    }

    for (end_condition_id, count) in end_condition_inbound {
        if count != 1 {
            violations.push(format!(
                "endCondition '{end_condition_id}' has {count} inbound state connections; exactly one is required"
            ));
        }
    }

    for (end_condition_id, count) in end_condition_other {
        if count > 0 {
            violations.push(format!(
                "endCondition '{end_condition_id}' has {count} non-state connections; none are allowed"
            ));
        }
    }

    for node in &diagram.nodes {
        let crate::model::Node::Register(register) = node else {
            continue;
        };
        let inputs = register_inputs
            .get(register.id.as_str())
            .cloned()
            .unwrap_or_default();
        if inputs.is_empty() {
            violations.push(format!(
                "register '{}' has no input state connections; at least one is required",
                register.id
            ));
        }
        let output_count = register_outputs
            .get(register.id.as_str())
            .copied()
            .unwrap_or(0);
        if output_count != 1 {
            violations.push(format!(
                "register '{}' has {output_count} output activator state connections; exactly one is required",
                register.id
            ));
        }

        match register_formula_variables(register.formula.as_str()) {
            Ok(vars) => {
                let declared = inputs.keys().copied().collect::<BTreeSet<_>>();
                for missing in vars.difference(&declared) {
                    violations.push(format!(
                        "register '{}': formula references undeclared input letter '{}'",
                        register.id, missing
                    ));
                }
                for unused in declared.difference(&vars) {
                    violations.push(format!(
                        "register '{}': input letter '{}' is not referenced by formula",
                        register.id, unused
                    ));
                }
            }
            Err(err) => violations.push(format!(
                "register '{}': formula {:?} is not resolvable: {err}",
                register.id, register.formula
            )),
        }
    }

    if violations.is_empty() {
        Ok(())
    } else {
        Err(EngineError::Validation(violations))
    }
}

fn target_capacity(diagram: &Diagram, target_id: &str) -> Option<u64> {
    diagram.nodes.iter().find_map(|node| match node {
        crate::model::Node::Pool(pool) if pool.id == target_id => pool.capacity,
        _ => None,
    })
}

fn dice_label_without_explicit_faces(label: &str) -> bool {
    let Some((count, faces)) = label.split_once('D') else {
        return false;
    };
    if faces.is_empty() {
        count.is_empty() || nonzero_decimal_without_leading_zero(count)
    } else {
        false
    }
}

fn nonzero_decimal_without_leading_zero(value: &str) -> bool {
    let mut chars = value.chars();
    matches!(chars.next(), Some('1'..='9')) && chars.all(|c| c.is_ascii_digit())
}

fn fixed_integer_flow_label(label: &str) -> bool {
    label == "0" || nonzero_decimal_without_leading_zero(label)
}

fn endpoint_pair_is_pool_to_pool(diagram: &Diagram, connection: &crate::model::Connection) -> bool {
    let origin = diagram
        .nodes
        .iter()
        .find(|node| node.id() == connection.origin_id);
    let target = diagram
        .nodes
        .iter()
        .find(|node| node.id() == connection.target_id);
    matches!((origin, target), (Some(origin), Some(target)) if origin.is_pool() && target.is_pool())
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(dead_code)] // Kept visible to tests and endpoint-validation helpers.
pub(crate) enum StateConnectionClassification {
    ConditionActivator {
        origin_node_id: String,
        target_node_id: String,
    },
    RegisterInput {
        origin_pool_id: String,
        target_register_id: String,
        letter: char,
    },
    NodeModifier {
        origin_pool_id: String,
        target_pool_id: String,
    },
    LabelModifier {
        origin_pool_id: String,
        target_connection_id: String,
    },
    Trigger {
        origin_pool_id: String,
        target_drain_id: String,
        reverse: bool,
    },
}

#[allow(dead_code)] // Kept visible to tests and endpoint-validation helpers.
pub(crate) fn classify_state_connection(
    diagram: &Diagram,
    connection: &crate::model::Connection,
) -> Result<StateConnectionClassification, String> {
    if connection.kind != ConnectionKind::State {
        return Err(format!(
            "connection {}: expected state connection, got resource",
            connection.id
        ));
    }

    let origin = diagram
        .nodes
        .iter()
        .find(|node| node.id() == connection.origin_id);
    let Some(origin) = origin else {
        return Err(format!(
            "connection {}: originId '{}' references no node",
            connection.id, connection.origin_id
        ));
    };

    let target_node = diagram
        .nodes
        .iter()
        .find(|node| node.id() == connection.target_id);
    let target_resource = diagram.connections.iter().find(|candidate| {
        candidate.kind == ConnectionKind::Resource && candidate.id == connection.target_id
    });

    if target_node.is_some() && target_resource.is_some() {
        return Err(format!(
            "connection {}: targetId '{}' is ambiguous; it matches both a node and a resource connection",
            connection.id, connection.target_id
        ));
    }

    if let Some(target_node) = target_node {
        if target_node.is_register() {
            let Some(letter) = register_input_letter(connection.label.as_str()) else {
                return Err(format!(
                    "connection {}: register input label {:?} must be a single lowercase letter",
                    connection.id, connection.label
                ));
            };
            if !origin.is_pool() {
                return Err(format!(
                    "connection {}: register input origin '{}' must be a pool",
                    connection.id, connection.origin_id
                ));
            }
            return Ok(StateConnectionClassification::RegisterInput {
                origin_pool_id: connection.origin_id.clone(),
                target_register_id: connection.target_id.clone(),
                letter,
            });
        }

        if register_input_letter(connection.label.as_str()).is_some() {
            return Err(format!(
                "connection {}: single-letter register input label {:?} must target a register",
                connection.id, connection.label
            ));
        }

        if origin.is_register() {
            if target_node.is_source() || target_node.is_drain() || target_node.is_end_condition() {
                crate::condition::resolve_condition(&connection.label, 0).map_err(|err| {
                    format!(
                        "connection {}: condition label {:?} is not resolvable: {err}",
                        connection.id, connection.label
                    )
                })?;
                if target_node.is_drain() && !target_node.is_automatic_drain() {
                    return Err(format!(
                        "connection {}: activator target '{}' must be an automatic drain",
                        connection.id, connection.target_id
                    ));
                }
                return Ok(StateConnectionClassification::ConditionActivator {
                    origin_node_id: connection.origin_id.clone(),
                    target_node_id: connection.target_id.clone(),
                });
            }
            return Err(format!(
                "connection {}: register-origin outputs must be condition activators targeting source, automatic drain, or endCondition",
                connection.id
            ));
        }

        if !origin.is_pool() {
            if target_node.is_source() || target_node.is_drain() || target_node.is_end_condition() {
                return Err(format!(
                    "connection {}: activator origins must be pool nodes or register nodes",
                    connection.id
                ));
            }
            return Err(format!(
                "connection {}: state endpoint pair '{} -> {}' is not supported in M1: origin must be a pool",
                connection.id, connection.origin_id, connection.target_id
            ));
        }

        match crate::trigger::resolve_trigger(&connection.label) {
            Ok(kind) => {
                if !target_node.is_drain() {
                    return Err(format!(
                        "connection {}: trigger label {:?} must target a passive drain",
                        connection.id, connection.label
                    ));
                }
                return Ok(StateConnectionClassification::Trigger {
                    origin_pool_id: connection.origin_id.clone(),
                    target_drain_id: connection.target_id.clone(),
                    reverse: kind == sim_expression::TriggerKind::Reverse,
                });
            }
            Err(EngineError::Trigger(_)) => {}
            Err(_) => unreachable!("resolve_trigger only returns Trigger errors"),
        }

        if target_node.is_source() || target_node.is_drain() || target_node.is_end_condition() {
            crate::condition::resolve_condition(&connection.label, 0).map_err(|err| {
                format!(
                    "connection {}: condition label {:?} is not resolvable: {err}",
                    connection.id, connection.label
                )
            })?;
            if target_node.is_drain() && !target_node.is_automatic_drain() {
                return Err(format!(
                    "connection {}: activator target '{}' must be an automatic drain",
                    connection.id, connection.target_id
                ));
            }
            return Ok(StateConnectionClassification::ConditionActivator {
                origin_node_id: connection.origin_id.clone(),
                target_node_id: connection.target_id.clone(),
            });
        }

        if target_node.is_pool() {
            crate::modifier::resolve_modifier(&connection.label).map_err(|err| {
                format!(
                    "connection {}: modifier label {:?} is not resolvable: {err}",
                    connection.id, connection.label
                )
            })?;
            return Ok(StateConnectionClassification::NodeModifier {
                origin_pool_id: connection.origin_id.clone(),
                target_pool_id: connection.target_id.clone(),
            });
        }

        return Err(format!(
            "connection {}: state endpoint pair '{} -> {}' is not supported in M1",
            connection.id, connection.origin_id, connection.target_id
        ));
    }

    if target_resource.is_some() {
        if register_input_letter(connection.label.as_str()).is_some() {
            return Err(format!(
                "connection {}: single-letter register input label {:?} must target a register",
                connection.id, connection.label
            ));
        }
        if !origin.is_pool() {
            return Err(format!(
                "connection {}: modifier origins must be pool nodes",
                connection.id
            ));
        }
        crate::modifier::resolve_modifier(&connection.label).map_err(|err| {
            format!(
                "connection {}: modifier label {:?} is not resolvable: {err}",
                connection.id, connection.label
            )
        })?;
        // Classification only: check_endpoints still enforces integer-only
        // label modifiers and fixed-integer resource target labels.
        return Ok(StateConnectionClassification::LabelModifier {
            origin_pool_id: connection.origin_id.clone(),
            target_connection_id: connection.target_id.clone(),
        });
    }

    Err(format!(
        "connection {}: targetId '{}' references no node or resource connection",
        connection.id, connection.target_id
    ))
}

pub(crate) fn register_input_letter(label: &str) -> Option<char> {
    let mut chars = label.chars();
    let letter = chars.next()?;
    if chars.next().is_none() && letter.is_ascii_lowercase() {
        Some(letter)
    } else {
        None
    }
}

struct AllLettersEnv;

impl Environment for AllLettersEnv {
    fn node_value(&self, id: &str) -> Option<f64> {
        register_input_letter(id).map(|_| 0.0)
    }

    fn default_die(&self) -> Option<u32> {
        None
    }
}

fn register_formula_variables(formula: &str) -> Result<BTreeSet<char>, EngineError> {
    crate::formula::resolve_formula(formula, &AllLettersEnv)?;

    let mut vars = BTreeSet::new();
    let mut pos = 0;
    loop {
        skip_ws_str(formula, &mut pos);
        let Some(variable) = formula[pos..].chars().next() else {
            break;
        };
        if variable.is_ascii_lowercase() {
            vars.insert(variable);
        }
        pos += variable.len_utf8();

        skip_ws_str(formula, &mut pos);
        if let Some(op) = ["==", "!=", ">=", "<=", "=", ">", "<"]
            .iter()
            .find(|op| formula[pos..].starts_with(**op))
        {
            pos += op.len();
        }

        skip_ws_str(formula, &mut pos);
        if formula[pos..].starts_with('-') {
            pos += 1;
        }
        while let Some(c) = formula[pos..].chars().next() {
            if c.is_ascii_digit() {
                pos += c.len_utf8();
            } else {
                break;
            }
        }

        skip_ws_str(formula, &mut pos);
        if pos >= formula.len() {
            break;
        }
        if formula[pos..].starts_with("and") {
            pos += "and".len();
        } else {
            break;
        }
    }

    Ok(vars)
}

fn skip_ws_str(s: &str, pos: &mut usize) {
    while let Some(c) = s[*pos..].chars().next() {
        if c.is_ascii_whitespace() {
            *pos += c.len_utf8();
        } else {
            break;
        }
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
/// are part of the deterministic dice draw order, so a duplicate would make the
/// connection ordering ambiguous. Each duplicated id is reported once.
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
    use crate::model::{
        ActivationMode, Connection, ConnectionKind, ConverterNode, DelayNode, DrainNode,
        EndConditionNode, Node, PoolNode, Resources, SourceNode,
    };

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
            default_die: None,
            nodes: Vec::new(),
            connections,
        }
    }

    fn source(id: &str) -> Node {
        Node::Source(SourceNode {
            id: id.to_string(),
            label: None,
            activation_mode: ActivationMode::Automatic,
            show_in_chart: None,
        })
    }

    fn pool(id: &str) -> Node {
        Node::Pool(PoolNode {
            id: id.to_string(),
            label: None,
            show_in_chart: false,
            resources: Resources { default: 0 },
            capacity: None,
            overflow_action: None,
        })
    }

    fn drain(id: &str) -> Node {
        Node::Drain(DrainNode {
            id: id.to_string(),
            label: None,
            activation_mode: ActivationMode::Automatic,
            show_in_chart: None,
        })
    }

    fn converter(id: &str) -> Node {
        Node::Converter(ConverterNode {
            id: id.to_string(),
            label: None,
            activation_mode: ActivationMode::Automatic,
            show_in_chart: None,
        })
    }

    fn delay(id: &str) -> Node {
        Node::Delay(DelayNode {
            id: id.to_string(),
            label: None,
            activation_mode: ActivationMode::Automatic,
            show_in_chart: false,
        })
    }

    fn end_condition(id: &str) -> Node {
        Node::EndCondition(EndConditionNode {
            id: id.to_string(),
            label: None,
            show_in_chart: None,
        })
    }

    fn endpoint_conn(id: &str, origin_id: &str, target_id: &str, label: &str) -> Connection {
        Connection {
            id: id.to_string(),
            kind: ConnectionKind::Resource,
            origin_id: origin_id.to_string(),
            target_id: target_id.to_string(),
            label: label.to_string(),
        }
    }

    fn state_conn(id: &str, origin_id: &str, target_id: &str, label: &str) -> Connection {
        Connection {
            id: id.to_string(),
            kind: ConnectionKind::State,
            origin_id: origin_id.to_string(),
            target_id: target_id.to_string(),
            label: label.to_string(),
        }
    }

    fn diagram(nodes: Vec<Node>) -> Diagram {
        Diagram {
            version: 1,
            id: None,
            name: None,
            default_die: None,
            nodes,
            connections: Vec::new(),
        }
    }

    fn endpoint_diagram(connections: Vec<Connection>) -> Diagram {
        Diagram {
            version: 1,
            id: None,
            name: None,
            default_die: None,
            nodes: vec![
                source("src"),
                pool("pool"),
                pool("other_pool"),
                drain("drain"),
                drain("other_drain"),
            ],
            connections,
        }
    }

    fn endpoint_diagram_with_default_die(connections: Vec<Connection>) -> Diagram {
        Diagram {
            default_die: Some(6),
            ..endpoint_diagram(connections)
        }
    }

    fn converter_endpoint_diagram(connections: Vec<Connection>) -> Diagram {
        Diagram {
            version: 1,
            id: None,
            name: None,
            default_die: None,
            nodes: vec![
                source("src"),
                pool("pool"),
                pool("other_pool"),
                pool("raw"),
                converter("conv"),
                drain("drain"),
                drain("other_drain"),
            ],
            connections,
        }
    }

    fn delay_endpoint_diagram(connections: Vec<Connection>) -> Diagram {
        Diagram {
            version: 1,
            id: None,
            name: None,
            default_die: None,
            nodes: vec![pool("pool"), pool("other_pool"), delay("delay")],
            connections,
        }
    }

    fn end_condition_endpoint_diagram(connections: Vec<Connection>) -> Diagram {
        Diagram {
            version: 1,
            id: None,
            name: None,
            default_die: None,
            nodes: vec![
                source("src"),
                pool("pool"),
                pool("other_pool"),
                drain("drain"),
                drain("other_drain"),
                end_condition("ec"),
            ],
            connections,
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

    #[test]
    fn endpoint_matrix_accepts_source_to_pool_pool_to_pool_and_pool_to_drain() {
        let d = converter_endpoint_diagram(vec![
            endpoint_conn("fill", "src", "pool", "1"),
            endpoint_conn("transfer", "other_pool", "pool", "all"),
            endpoint_conn("empty", "pool", "drain", "all"),
            endpoint_conn("convert_in", "raw", "conv", "2"),
            endpoint_conn("convert_out", "conv", "other_pool", "1"),
        ]);
        assert!(check_endpoints(&d).is_ok());
    }

    #[test]
    fn endpoint_matrix_accepts_pool_to_delay_to_pool() {
        let d = delay_endpoint_diagram(vec![
            endpoint_conn("in", "pool", "delay", "1"),
            endpoint_conn("out", "delay", "other_pool", "3"),
        ]);
        assert!(check_endpoints(&d).is_ok());
    }

    #[test]
    fn endpoint_matrix_accepts_pool_to_end_condition_state() {
        let d = end_condition_endpoint_diagram(vec![state_conn("stop", "pool", "ec", ">=3")]);
        assert!(check_endpoints(&d).is_ok());
    }

    #[test]
    fn endpoint_matrix_accepts_pool_to_source_and_drain_state_activators() {
        let d = endpoint_diagram(vec![
            state_conn("gate_source", "pool", "src", ">=3"),
            state_conn("gate_drain", "other_pool", "drain", "<=9"),
            state_conn("gate_drain_again", "pool", "drain", "1"),
        ]);
        assert!(check_endpoints(&d).is_ok());
    }

    #[test]
    fn state_classifier_rejects_resource_connections() {
        let d = endpoint_diagram(vec![endpoint_conn("grow", "src", "pool", "1")]);
        let err = classify_state_connection(&d, &d.connections[0]).unwrap_err();

        assert!(err.contains("expected state connection"), "got: {err}");
    }

    #[test]
    fn state_classifier_distinguishes_condition_and_modifier_targets() {
        let d = endpoint_diagram(vec![
            endpoint_conn("grow", "src", "pool", "1"),
            state_conn("gate_source", "pool", "src", ">=1"),
            state_conn("node_mod", "pool", "other_pool", "+2"),
            state_conn("label_mod", "pool", "grow", "+1"),
        ]);

        assert_eq!(
            classify_state_connection(&d, &d.connections[1]).unwrap(),
            StateConnectionClassification::ConditionActivator {
                origin_node_id: "pool".to_string(),
                target_node_id: "src".to_string()
            }
        );
        assert_eq!(
            classify_state_connection(&d, &d.connections[2]).unwrap(),
            StateConnectionClassification::NodeModifier {
                origin_pool_id: "pool".to_string(),
                target_pool_id: "other_pool".to_string()
            }
        );
        assert_eq!(
            classify_state_connection(&d, &d.connections[3]).unwrap(),
            StateConnectionClassification::LabelModifier {
                origin_pool_id: "pool".to_string(),
                target_connection_id: "grow".to_string()
            }
        );
    }

    #[test]
    fn endpoint_matrix_accepts_node_and_integer_label_modifiers() {
        let d = endpoint_diagram(vec![
            endpoint_conn("grow", "src", "pool", "2"),
            state_conn("node_mod", "pool", "other_pool", "-1/2"),
            state_conn("label_mod", "pool", "grow", "+3"),
        ]);

        assert!(check_endpoints(&d).is_ok());
    }

    #[test]
    fn label_modifier_target_labels_are_checked_syntactically() {
        let d = endpoint_diagram_with_default_die(vec![
            endpoint_conn("dice", "src", "pool", "D"),
            endpoint_conn("empty", "pool", "drain", "all"),
            state_conn("mod_dice", "pool", "dice", "+1"),
            state_conn("mod_all", "other_pool", "empty", "+1"),
        ]);

        match check_endpoints(&d) {
            Err(EngineError::Validation(v)) => {
                assert_eq!(
                    v.iter()
                        .filter(|m| m.contains("fixed integer resource label"))
                        .count(),
                    2,
                    "D and all labels are rejected syntactically: {v:?}"
                );
                assert!(
                    !v.iter().any(|m| m.contains("requires diagram.defaultDie")),
                    "defaultDie was present, so bare-dice default validation should not fire: {v:?}"
                );
            }
            other => panic!("expected Validation, got: {other:?}"),
        }
    }

    #[test]
    fn state_classifier_uses_target_context_for_label_grammar() {
        let condition_on_pool =
            endpoint_diagram(vec![state_conn("bad", "pool", "other_pool", ">=1")]);
        let err = classify_state_connection(&condition_on_pool, &condition_on_pool.connections[0])
            .unwrap_err();
        assert!(err.contains("modifier label"), "got: {err}");

        let modifier_on_source = endpoint_diagram(vec![state_conn("bad", "pool", "src", "+1")]);
        let err =
            classify_state_connection(&modifier_on_source, &modifier_on_source.connections[0])
                .unwrap_err();
        assert!(err.contains("condition label"), "got: {err}");
    }

    #[test]
    fn state_classifier_rejects_ambiguous_node_and_connection_target() {
        let d = Diagram {
            version: 1,
            id: None,
            name: None,
            default_die: None,
            nodes: vec![source("src"), pool("pool"), pool("grow")],
            connections: vec![
                endpoint_conn("grow", "src", "pool", "1"),
                state_conn("mod", "pool", "grow", "+1"),
            ],
        };

        let err = classify_state_connection(&d, &d.connections[1]).unwrap_err();
        assert!(err.contains("ambiguous"), "got: {err}");
    }

    #[test]
    fn end_condition_requires_one_inbound_state_connection() {
        let missing = end_condition_endpoint_diagram(vec![]);
        match check_endpoints(&missing) {
            Err(EngineError::Validation(v)) => assert!(
                v.iter().any(|m| {
                    m.contains("endCondition 'ec'") && m.contains("0 inbound state connections")
                }),
                "got: {v:?}"
            ),
            other => panic!("expected Validation, got: {other:?}"),
        }

        let duplicate = end_condition_endpoint_diagram(vec![
            state_conn("a", "pool", "ec", ">=3"),
            state_conn("b", "other_pool", "ec", ">=4"),
        ]);
        match check_endpoints(&duplicate) {
            Err(EngineError::Validation(v)) => assert!(
                v.iter().any(|m| {
                    m.contains("endCondition 'ec'") && m.contains("2 inbound state connections")
                }),
                "got: {v:?}"
            ),
            other => panic!("expected Validation, got: {other:?}"),
        }
    }

    #[test]
    fn state_connection_must_have_pool_origin_and_supported_target() {
        for (origin, target) in [
            ("src", "ec"),
            ("drain", "ec"),
            ("pool", "conv"),
            ("src", "drain"),
        ] {
            let d = if target == "conv" {
                converter_endpoint_diagram(vec![state_conn("bad", origin, target, ">=1")])
            } else {
                end_condition_endpoint_diagram(vec![state_conn("bad", origin, target, ">=1")])
            };
            match check_endpoints(&d) {
                Err(EngineError::Validation(v)) => assert!(
                    v.iter().any(|m| {
                        m.contains("state endpoint pair")
                            || m.contains("activator origins must be pool nodes or register nodes")
                    }),
                    "{origin}->{target} got: {v:?}"
                ),
                other => panic!("expected Validation for {origin}->{target}, got: {other:?}"),
            }
        }

        let condition_on_node_modifier =
            end_condition_endpoint_diagram(vec![state_conn("bad", "pool", "other_pool", ">=1")]);
        match check_endpoints(&condition_on_node_modifier) {
            Err(EngineError::Validation(v)) => assert!(
                v.iter().any(|m| m.contains("modifier label")),
                "pool->pool with condition label got: {v:?}"
            ),
            other => panic!("expected Validation for pool->pool condition, got: {other:?}"),
        }
    }

    #[test]
    fn state_activator_condition_labels_must_resolve() {
        let d = endpoint_diagram(vec![state_conn("bad", "pool", "src", "D")]);
        match check_endpoints(&d) {
            Err(EngineError::Validation(v)) => assert!(
                v.iter()
                    .any(|m| { m.contains("condition label") && m.contains("not resolvable") }),
                "got: {v:?}"
            ),
            other => panic!("expected Validation, got: {other:?}"),
        }
    }

    #[test]
    fn state_activators_do_not_count_as_pool_outbound_pulls() {
        let d = endpoint_diagram(vec![
            endpoint_conn("empty", "pool", "drain", "1"),
            state_conn("gate_source", "pool", "src", ">=1"),
            state_conn("gate_drain", "pool", "other_drain", ">=1"),
        ]);
        assert!(check_endpoints(&d).is_ok());
    }

    #[test]
    fn resource_connections_cannot_touch_end_conditions() {
        for (origin, target) in [("pool", "ec"), ("ec", "pool")] {
            let d = end_condition_endpoint_diagram(vec![
                endpoint_conn("bad", origin, target, "1"),
                state_conn("state", "pool", "ec", ">=1"),
            ]);
            match check_endpoints(&d) {
                Err(EngineError::Validation(v)) => assert!(
                    v.iter()
                        .any(|m| m.contains("endCondition nodes cannot be resource endpoints")),
                    "{origin}->{target} got: {v:?}"
                ),
                other => panic!("expected Validation for {origin}->{target}, got: {other:?}"),
            }
        }
    }

    #[test]
    fn endpoint_matrix_rejects_unsupported_pairs() {
        for (origin, target) in [
            ("src", "drain"),
            ("drain", "pool"),
            ("drain", "other_drain"),
            ("drain", "src"),
            ("pool", "src"),
            ("src", "conv"),
            ("conv", "drain"),
            ("conv", "src"),
        ] {
            let d = if origin == "conv" || target == "conv" {
                converter_endpoint_diagram(vec![endpoint_conn("bad", origin, target, "1")])
            } else {
                endpoint_diagram(vec![endpoint_conn("bad", origin, target, "1")])
            };
            match check_endpoints(&d) {
                Err(EngineError::Validation(v)) => assert!(
                    v.iter().any(|m| m.contains("not supported in M1")),
                    "{origin}->{target} got: {v:?}"
                ),
                other => panic!("expected Validation for {origin}->{target}, got: {other:?}"),
            }
        }
    }

    #[test]
    fn source_to_pool_all_label_is_rejected() {
        let d = endpoint_diagram(vec![endpoint_conn("fill", "src", "pool", "all")]);
        match check_endpoints(&d) {
            Err(EngineError::Validation(v)) => assert!(
                v.iter().any(|m| m.contains("only valid for pull")),
                "got: {v:?}"
            ),
            other => panic!("expected Validation, got: {other:?}"),
        }
    }

    #[test]
    fn bare_dice_labels_require_default_die() {
        let d = endpoint_diagram(vec![
            endpoint_conn("bare_one", "src", "pool", "D"),
            endpoint_conn("bare_two", "other_pool", "pool", "2D"),
            endpoint_conn("explicit", "pool", "drain", "D6"),
        ]);

        match check_endpoints(&d) {
            Err(EngineError::Validation(v)) => {
                assert_eq!(
                    v.iter()
                        .filter(|m| m.contains("requires diagram.defaultDie"))
                        .count(),
                    2,
                    "only D and 2D require defaultDie: {v:?}"
                );
                assert!(v.iter().any(|m| m.contains("bare_one")), "got: {v:?}");
                assert!(v.iter().any(|m| m.contains("bare_two")), "got: {v:?}");
                assert!(!v.iter().any(|m| m.contains("explicit")), "got: {v:?}");
            }
            other => panic!("expected Validation, got: {other:?}"),
        }
    }

    #[test]
    fn bare_dice_labels_accept_default_die() {
        let d = endpoint_diagram_with_default_die(vec![
            endpoint_conn("bare_one", "src", "pool", "D"),
            endpoint_conn("bare_two", "other_pool", "pool", "2D"),
        ]);

        assert!(check_endpoints(&d).is_ok());
    }

    #[test]
    fn at_most_one_outbound_pull_connection() {
        let d = endpoint_diagram(vec![
            endpoint_conn("empty_a", "pool", "drain", "1"),
            endpoint_conn("empty_b", "pool", "other_pool", "1"),
        ]);
        match check_endpoints(&d) {
            Err(EngineError::Validation(v)) => {
                assert!(v.iter().any(|m| m.contains("at most one")), "got: {v:?}")
            }
            other => panic!("expected Validation, got: {other:?}"),
        }
    }

    #[test]
    fn converter_requires_exactly_one_inbound_and_one_outbound() {
        let missing_out =
            converter_endpoint_diagram(vec![endpoint_conn("in", "pool", "conv", "2")]);
        match check_endpoints(&missing_out) {
            Err(EngineError::Validation(v)) => assert!(
                v.iter()
                    .any(|m| m.contains("exactly one") && m.contains("outbound")),
                "got: {v:?}"
            ),
            other => panic!("expected Validation, got: {other:?}"),
        }

        let duplicate_in = converter_endpoint_diagram(vec![
            endpoint_conn("in_a", "pool", "conv", "2"),
            endpoint_conn("in_b", "other_pool", "conv", "2"),
            endpoint_conn("out", "conv", "pool", "1"),
        ]);
        match check_endpoints(&duplicate_in) {
            Err(EngineError::Validation(v)) => {
                assert!(v.iter().any(|m| m.contains("2 inbound")), "got: {v:?}")
            }
            other => panic!("expected Validation, got: {other:?}"),
        }
    }

    #[test]
    fn converter_rejects_all_on_input_or_output() {
        for (id, origin, target) in [("in", "pool", "conv"), ("out", "conv", "other_pool")] {
            let d = converter_endpoint_diagram(vec![
                endpoint_conn(id, origin, target, "all"),
                endpoint_conn("other", "conv", "other_pool", "1"),
            ]);
            match check_endpoints(&d) {
                Err(EngineError::Validation(v)) => assert!(
                    v.iter().any(|m| m.contains("not valid on converter")),
                    "{origin}->{target} got: {v:?}"
                ),
                other => panic!("expected Validation for {origin}->{target}, got: {other:?}"),
            }
        }
    }

    #[test]
    fn delay_requires_exactly_one_inbound_and_one_outbound() {
        let missing_out = delay_endpoint_diagram(vec![endpoint_conn("in", "pool", "delay", "1")]);
        match check_endpoints(&missing_out) {
            Err(EngineError::Validation(v)) => assert!(
                v.iter()
                    .any(|m| m.contains("delay 'delay'") && m.contains("0 outbound")),
                "got: {v:?}"
            ),
            other => panic!("expected Validation, got: {other:?}"),
        }

        let duplicate_in = delay_endpoint_diagram(vec![
            endpoint_conn("in_a", "pool", "delay", "1"),
            endpoint_conn("in_b", "other_pool", "delay", "1"),
            endpoint_conn("out", "delay", "other_pool", "3"),
        ]);
        match check_endpoints(&duplicate_in) {
            Err(EngineError::Validation(v)) => assert!(
                v.iter()
                    .any(|m| m.contains("delay 'delay'") && m.contains("2 inbound")),
                "got: {v:?}"
            ),
            other => panic!("expected Validation, got: {other:?}"),
        }
    }

    #[test]
    fn delay_rejects_all_dice_and_non_positive_steps() {
        for (id, origin, target, label, expected) in [
            ("all_in", "pool", "delay", "all", "delay input label"),
            ("dice_in", "pool", "delay", "D6", "delay input label"),
            (
                "all_out",
                "delay",
                "other_pool",
                "all",
                "delay output steps label",
            ),
            (
                "dice_out",
                "delay",
                "other_pool",
                "D6",
                "delay output steps label",
            ),
            (
                "zero_out",
                "delay",
                "other_pool",
                "0",
                "delay output steps must be positive",
            ),
        ] {
            let paired = if origin == "delay" {
                endpoint_conn("in", "pool", "delay", "1")
            } else {
                endpoint_conn("out", "delay", "other_pool", "3")
            };
            let d = delay_endpoint_diagram(vec![endpoint_conn(id, origin, target, label), paired]);
            match check_endpoints(&d) {
                Err(EngineError::Validation(v)) => assert!(
                    v.iter().any(|m| m.contains(expected)),
                    "{origin}->{target} {label:?} got: {v:?}"
                ),
                other => panic!("expected Validation for {origin}->{target}, got: {other:?}"),
            }
        }
    }

    #[test]
    fn capacity_pool_rejects_second_inbound() {
        let mut d = endpoint_diagram(vec![
            endpoint_conn("fill", "src", "pool", "1"),
            endpoint_conn("transfer", "other_pool", "pool", "1"),
        ]);
        if let Node::Pool(pool) = d.nodes.iter_mut().find(|n| n.id() == "pool").unwrap() {
            pool.capacity = Some(3);
        }
        match check_endpoints(&d) {
            Err(EngineError::Validation(v)) => {
                assert!(v.iter().any(|m| m.contains("inbound")), "got: {v:?}")
            }
            other => panic!("expected Validation, got: {other:?}"),
        }
    }

    #[test]
    fn self_loop_is_rejected_before_pair_acceptance() {
        let d = endpoint_diagram(vec![endpoint_conn("loop", "pool", "pool", "1")]);
        match check_endpoints(&d) {
            Err(EngineError::Validation(v)) => {
                assert!(v.iter().any(|m| m.contains("self-loop")), "got: {v:?}")
            }
            other => panic!("expected Validation, got: {other:?}"),
        }
    }

    #[test]
    fn initial_over_capacity_is_rejected() {
        let mut d = endpoint_diagram(vec![]);
        if let Node::Pool(pool) = d.nodes.iter_mut().find(|n| n.id() == "pool").unwrap() {
            pool.resources.default = 4;
            pool.capacity = Some(3);
        }
        match check_endpoints(&d) {
            Err(EngineError::Validation(v)) => assert!(
                v.iter()
                    .any(|m| m.contains("initial resources.default 4 exceeds capacity 3")),
                "got: {v:?}"
            ),
            other => panic!("expected Validation, got: {other:?}"),
        }
    }
}
