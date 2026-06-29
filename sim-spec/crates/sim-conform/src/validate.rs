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
//!    resource connection is source-to-pool, a pull (pool-to-drain,
//!    pool-to-pool, pool-to-converter, or pool-to-delay), converter-to-pool, or
//!    delay-to-pool; every state
//!    connection is a pool-origin activator targeting a source, drain, or
//!    endCondition; `"all"` is valid only on drain and pool-to-pool pull
//!    connections. State connections are either condition-label activators
//!    (pool to source/drain/endCondition) or modifier-label modifiers (pool to a
//!    pool node or fixed-integer resource connection id).
//! 3. Fixture self-consistency rules from `docs/fixture-format.md` (only when the
//!    input is a fixture, not a bare diagram):
//!    1. `expect.series` / `expect.batch.series` key-set equals the diagram's
//!       `showInChart` nodes exactly;
//!    2. each ordinary quick series or batch row length == `run.steps + 1`
//!       (end-conditioned quick series may be shorter);
//!    3. `run.mode` is `"quick"` or `"multiple"`, with `iterations` only on
//!       multiple runs;
//!    4. every expected series/matrix/integer-stat value is a non-negative
//!       integer, and every float-stat value is a non-negative finite number;
//!    5. every series row's step-0 value equals that node's initial held-resource
//!       count.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use serde_json::Value;

use crate::fixture::{Batch, Diagram, Fixture, Node};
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
    let mut outbound_pulls = BTreeMap::<&str, usize>::new();
    let mut inbound_to_capacity_pool = BTreeMap::<&str, usize>::new();
    let mut converter_inbound = BTreeMap::<&str, usize>::new();
    let mut converter_outbound = BTreeMap::<&str, usize>::new();
    let mut delay_inbound = BTreeMap::<&str, usize>::new();
    let mut delay_outbound = BTreeMap::<&str, usize>::new();
    let mut trigger_targets = BTreeMap::<&str, usize>::new();
    let mut activator_targets = BTreeMap::<&str, usize>::new();
    let mut register_inputs = BTreeMap::<&str, BTreeSet<char>>::new();
    let mut register_outputs = BTreeMap::<&str, usize>::new();
    let mut seen_node_ids = BTreeSet::<&str>::new();
    let mut duplicate_node_ids = BTreeSet::<&str>::new();
    let mut seen_connection_ids = BTreeSet::<&str>::new();
    let mut duplicate_connection_ids = BTreeSet::<&str>::new();
    let all_connection_ids: BTreeSet<&str> = diagram
        .connections
        .iter()
        .map(|connection| connection.id.as_str())
        .collect();
    let mut node_modifier_targets = BTreeSet::<&str>::new();
    let has_modifier = diagram
        .connections
        .iter()
        .any(|c| c.kind == "state" && is_modifier_label(&c.label));

    for node in &diagram.nodes {
        if !seen_node_ids.insert(node.id()) {
            duplicate_node_ids.insert(node.id());
        }
        if let Node::Pool(pool) = node {
            if let Some(capacity) = pool.capacity {
                let initial = node.initial_count().unwrap_or(0);
                if initial > capacity {
                    out.push(format!(
                        "pool '{}': initial resources {initial} exceed capacity {capacity}",
                        pool.id
                    ));
                }
            }
        } else if let Node::Converter(_) = node {
            converter_inbound.insert(node.id(), 0);
            converter_outbound.insert(node.id(), 0);
        } else if let Node::Delay(_) = node {
            delay_inbound.insert(node.id(), 0);
            delay_outbound.insert(node.id(), 0);
        } else if let Node::Register(register) = node {
            register_inputs.insert(node.id(), BTreeSet::new());
            register_outputs.insert(node.id(), 0);
            if register.mode != "passive" {
                out.push(format!(
                    "register '{}': mode must be \"passive\"",
                    register.id
                ));
            }
        }
    }

    if has_modifier {
        for node_id in &seen_node_ids {
            if all_connection_ids.contains(node_id) {
                out.push(format!(
                    "modifier diagrams require node and connection ids to be disjoint; id '{node_id}' is used by both"
                ));
            }
        }
    }

    for c in &diagram.connections {
        if !seen_connection_ids.insert(c.id.as_str()) {
            duplicate_connection_ids.insert(c.id.as_str());
        }
        if c.kind == "resource"
            && dice_label_requires_default_die(&c.label)
            && diagram.default_die.is_none()
        {
            out.push(format!(
                "connection {}: dice label '{}' requires diagram.defaultDie",
                c.id, c.label
            ));
        }

        let origin = diagram.nodes.iter().find(|n| n.id() == c.origin_id);
        let target = diagram.nodes.iter().find(|n| n.id() == c.target_id);
        let target_connection = diagram
            .connections
            .iter()
            .find(|candidate| candidate.id == c.target_id);

        match (c.kind.as_str(), origin, target) {
            (_, None, _) => out.push(format!(
                "connection {}: originId '{}' references no node",
                c.id, c.origin_id
            )),
            ("state", Some(_), None) if is_modifier_label(&c.label) => match target_connection {
                Some(target_connection) if target_connection.kind == "resource" => {
                    if !matches!(origin, Some(Node::Pool(_))) {
                        out.push(format!(
                            "connection {}: modifier origins must be pool nodes",
                            c.id
                        ));
                    }
                    if !is_integer_modifier_label(&c.label) {
                        out.push(format!(
                            "connection {}: label modifier '{}' must use an integer modifier label",
                            c.id, c.label
                        ));
                    }
                    if !is_canonical_non_negative_integer(&target_connection.label) {
                        out.push(format!(
                                "connection {}: label modifier target '{}' must be a resource connection with a fixed non-negative integer label",
                                c.id, c.target_id
                            ));
                    }
                    let target_origin = diagram
                        .nodes
                        .iter()
                        .find(|n| n.id() == target_connection.origin_id);
                    let target_target = diagram
                        .nodes
                        .iter()
                        .find(|n| n.id() == target_connection.target_id);
                    if matches!(target_origin, Some(Node::Delay(_)))
                        || matches!(target_target, Some(Node::Delay(_)))
                    {
                        out.push(format!(
                            "connection {}: label modifiers cannot target delay resource connections",
                            c.id
                        ));
                    }
                }
                Some(_) => out.push(format!(
                    "connection {}: label modifier target '{}' must be a resource connection",
                    c.id, c.target_id
                )),
                None => out.push(format!(
                    "connection {}: targetId '{}' references no node or resource connection",
                    c.id, c.target_id
                )),
            },
            (_, _, None) => out.push(format!(
                "connection {}: targetId '{}' references no node",
                c.id, c.target_id
            )),
            (_, Some(_), Some(_)) if c.origin_id == c.target_id => out.push(format!(
                "connection {}: self-loop resource connection '{}' -> '{}' is not supported",
                c.id, c.origin_id, c.target_id
            )),
            ("resource", Some(Node::EndCondition(_)), Some(_))
            | ("resource", Some(_), Some(Node::EndCondition(_))) => out.push(format!(
                "connection {}: endCondition nodes cannot be resource connection endpoints",
                c.id
            )),
            ("resource", Some(Node::Source(_)), Some(Node::Pool(pool))) => {
                if c.label == "all" {
                    out.push(format!(
                        "connection {}: label \"all\" is only valid for pull connections",
                        c.id
                    ));
                }
                if pool.capacity.is_some() {
                    *inbound_to_capacity_pool
                        .entry(c.target_id.as_str())
                        .or_default() += 1;
                }
            }
            ("resource", Some(Node::Pool(_)), Some(Node::Drain(_))) => {
                *outbound_pulls.entry(c.origin_id.as_str()).or_default() += 1;
            }
            ("resource", Some(Node::Pool(_)), Some(Node::Pool(pool))) => {
                *outbound_pulls.entry(c.origin_id.as_str()).or_default() += 1;
                if pool.capacity.is_some() {
                    *inbound_to_capacity_pool
                        .entry(c.target_id.as_str())
                        .or_default() += 1;
                }
            }
            ("resource", Some(Node::Pool(_)), Some(Node::Converter(_))) => {
                if c.label == "all" {
                    out.push(format!(
                        "connection {}: label \"all\" is not valid on converter input",
                        c.id
                    ));
                }
                *outbound_pulls.entry(c.origin_id.as_str()).or_default() += 1;
                *converter_inbound.entry(c.target_id.as_str()).or_default() += 1;
            }
            ("resource", Some(Node::Converter(_)), Some(Node::Pool(pool))) => {
                if c.label == "all" {
                    out.push(format!(
                        "connection {}: label \"all\" is not valid on converter output",
                        c.id
                    ));
                }
                *converter_outbound.entry(c.origin_id.as_str()).or_default() += 1;
                if pool.capacity.is_some() {
                    *inbound_to_capacity_pool
                        .entry(c.target_id.as_str())
                        .or_default() += 1;
                }
            }
            ("resource", Some(Node::Pool(_)), Some(Node::Delay(_))) => {
                if c.label == "all" {
                    out.push(format!(
                        "connection {}: label \"all\" is not valid on delay input",
                        c.id
                    ));
                } else if is_dice_label(&c.label) {
                    out.push(format!(
                        "connection {}: dice label '{}' is not valid on delay input",
                        c.id, c.label
                    ));
                } else if !is_canonical_non_negative_integer(&c.label) {
                    out.push(format!(
                        "connection {}: delay input label '{}' must be a fixed non-negative integer",
                        c.id, c.label
                    ));
                }
                *outbound_pulls.entry(c.origin_id.as_str()).or_default() += 1;
                *delay_inbound.entry(c.target_id.as_str()).or_default() += 1;
            }
            ("resource", Some(Node::Delay(_)), Some(Node::Pool(pool))) => {
                if c.label == "all" {
                    out.push(format!(
                        "connection {}: label \"all\" is not valid on delay output",
                        c.id
                    ));
                } else if is_dice_label(&c.label) {
                    out.push(format!(
                        "connection {}: dice label '{}' is not valid on delay output",
                        c.id, c.label
                    ));
                } else if !is_canonical_positive_integer(&c.label) {
                    out.push(format!(
                        "connection {}: delay output label '{}' must be a fixed positive integer steps value",
                        c.id, c.label
                    ));
                }
                *delay_outbound.entry(c.origin_id.as_str()).or_default() += 1;
                if pool.capacity.is_some() {
                    *inbound_to_capacity_pool
                        .entry(c.target_id.as_str())
                        .or_default() += 1;
                }
            }
            ("resource", Some(_), Some(_)) => out.push(format!(
                "connection {}: endpoint pair '{} -> {}' is not supported in M1",
                c.id, c.origin_id, c.target_id
            )),
            ("state", Some(Node::Pool(_)), Some(Node::Register(_))) => {
                let Some(letter) = register_input_letter(&c.label) else {
                    out.push(format!(
                        "connection {}: register input label '{}' must be a single lowercase letter",
                        c.id, c.label
                    ));
                    continue;
                };
                let inputs = register_inputs.entry(c.target_id.as_str()).or_default();
                if !inputs.insert(letter) {
                    out.push(format!(
                        "register '{}': duplicate input letter '{}'",
                        c.target_id, letter
                    ));
                }
            }
            ("state", Some(_), Some(Node::Register(_))) => {
                if is_register_input_label(&c.label) {
                    out.push(format!(
                        "connection {}: register input origins must be pool nodes",
                        c.id
                    ));
                } else {
                    out.push(format!(
                        "connection {}: register input label '{}' must be a single lowercase letter",
                        c.id, c.label
                    ));
                }
            }
            ("state", Some(_), Some(_)) if is_register_input_label(&c.label) => {
                out.push(format!(
                    "connection {}: single-letter register input label '{}' must target a register",
                    c.id, c.label
                ));
            }
            (
                "state",
                Some(Node::Register(_)),
                Some(Node::Source(_) | Node::Drain(_) | Node::EndCondition(_)),
            ) => {
                if !is_condition_label(&c.label) {
                    out.push(format!(
                        "connection {}: register-origin output label '{}' must be a condition label",
                        c.id, c.label
                    ));
                } else {
                    *register_outputs.entry(c.origin_id.as_str()).or_default() += 1;
                    *activator_targets.entry(c.target_id.as_str()).or_default() += 1;
                    if let Some(Node::Drain(drain)) = target {
                        if is_passive_activation(drain.activation_mode.as_deref()) {
                            out.push(format!(
                                "connection {}: activators target only automatic drains; '{}' is passive",
                                c.id, c.target_id
                            ));
                        }
                    }
                }
            }
            ("state", Some(Node::Register(_)), Some(_)) => out.push(format!(
                "connection {}: register-origin outputs must be condition activators targeting source, automatic drain, or endCondition",
                c.id
            )),
            ("state", Some(Node::Pool(_)), Some(Node::Drain(drain)))
                if is_trigger_label(&c.label) =>
            {
                *trigger_targets.entry(c.target_id.as_str()).or_default() += 1;
                if !is_passive_activation(drain.activation_mode.as_deref()) {
                    out.push(format!(
                        "connection {}: trigger target '{}' must be a passive drain",
                        c.id, c.target_id
                    ));
                }
                let inbound_drain_resources = diagram
                    .connections
                    .iter()
                    .filter(|candidate| {
                        candidate.kind == "resource" && candidate.target_id == c.target_id
                    })
                    .count();
                if inbound_drain_resources != 1 {
                    out.push(format!(
                        "drain '{}': trigger target must have exactly one inbound pool-to-drain resource connection, found {inbound_drain_resources}",
                        c.target_id
                    ));
                }
                let inbound_origin_pulls = diagram
                    .connections
                    .iter()
                    .filter(|candidate| {
                        candidate.kind == "resource"
                            && candidate.target_id == c.origin_id
                            && matches!(
                                (
                                    diagram.nodes.iter().find(|n| n.id() == candidate.origin_id),
                                    diagram.nodes.iter().find(|n| n.id() == candidate.target_id),
                                ),
                                (Some(Node::Pool(_)), Some(Node::Pool(_)))
                            )
                    })
                    .collect::<Vec<_>>();
                if inbound_origin_pulls.len() != 1 {
                    out.push(format!(
                        "connection {}: trigger origin pool '{}' must have exactly one inbound pool-to-pool pull connection",
                        c.id, c.origin_id
                    ));
                } else if !is_canonical_non_negative_integer(&inbound_origin_pulls[0].label) {
                    out.push(format!(
                        "connection {}: trigger origin input '{}' must have a fixed non-negative integer label",
                        c.id, inbound_origin_pulls[0].id
                    ));
                }
            }
            ("state", Some(Node::Pool(_)), Some(Node::Source(_) | Node::EndCondition(_)))
                if is_trigger_label(&c.label) =>
            {
                out.push(format!(
                    "connection {}: trigger label '{}' must target a passive drain",
                    c.id, c.label
                ));
            }
            (
                "state",
                Some(Node::Pool(_)),
                Some(Node::Source(_) | Node::Drain(_) | Node::EndCondition(_)),
            ) => {
                if !is_condition_label(&c.label) {
                    out.push(format!(
                        "connection {}: activator label '{}' must be a condition label",
                        c.id, c.label
                    ));
                } else {
                    *activator_targets.entry(c.target_id.as_str()).or_default() += 1;
                    if let Some(Node::Drain(drain)) = target {
                        if is_passive_activation(drain.activation_mode.as_deref()) {
                            out.push(format!(
                                "connection {}: activators target only automatic drains; '{}' is passive",
                                c.id, c.target_id
                            ));
                        }
                    }
                }
            }
            ("state", Some(Node::Pool(_)), Some(Node::Pool(_))) => {
                if is_modifier_label(&c.label) {
                    node_modifier_targets.insert(c.target_id.as_str());
                } else {
                    out.push(format!(
                        "connection {}: node modifier label '{}' must be a modifier label",
                        c.id, c.label
                    ));
                }
            }
            ("state", Some(Node::Pool(_)), Some(Node::Converter(_) | Node::Delay(_))) => {
                out.push(format!(
                    "connection {}: modifiers cannot target converter or delay nodes",
                    c.id
                ))
            }
            (
                "state",
                Some(_),
                Some(
                    Node::Pool(_)
                    | Node::Source(_)
                    | Node::Drain(_)
                    | Node::EndCondition(_)
                    | Node::Converter(_)
                    | Node::Delay(_),
                ),
            ) if is_modifier_label(&c.label) => out.push(format!(
                "connection {}: modifier origins must be pool nodes",
                c.id
            )),
            ("state", Some(_), Some(Node::Source(_) | Node::Drain(_) | Node::EndCondition(_))) => {
                out.push(format!(
                    "connection {}: activator origins must be pool nodes or register nodes",
                    c.id
                ))
            }
            ("state", Some(_), Some(_)) => out.push(format!(
                "connection {}: state connections are limited to activators and modifiers",
                c.id
            )),
            (kind, Some(_), Some(_)) => out.push(format!(
                "connection {}: unsupported connection kind '{kind}'",
                c.id
            )),
        }
    }

    for c in diagram
        .connections
        .iter()
        .filter(|c| c.kind == "state" && is_modifier_label(&c.label))
    {
        if node_modifier_targets.contains(c.origin_id.as_str()) {
            out.push(format!(
                "connection {}: modifier origin '{}' is itself targeted by a node modifier; modifier chaining is out of scope",
                c.id, c.origin_id
            ));
        }
    }

    for node in &diagram.nodes {
        if let Node::Drain(drain) = node {
            if is_passive_activation(drain.activation_mode.as_deref()) {
                let trigger_count = trigger_targets.get(node.id()).copied().unwrap_or(0);
                if trigger_count != 1 {
                    out.push(format!(
                        "passive drain '{}' has {trigger_count} trigger state connections; exactly one is required",
                        node.id()
                    ));
                }
                let activator_count = activator_targets.get(node.id()).copied().unwrap_or(0);
                if activator_count > 0 {
                    out.push(format!(
                        "passive drain '{}' has {activator_count} activator state connections; passive drains are trigger-only",
                        node.id()
                    ));
                }
            }
        }
        if let Node::EndCondition(_) = node {
            let inbound_state = diagram
                .connections
                .iter()
                .filter(|c| c.kind == "state" && c.target_id == node.id())
                .count();
            if inbound_state != 1 {
                out.push(format!(
                    "endCondition '{}' has {inbound_state} inbound state connections; exactly one activator is required",
                    node.id()
                ));
            }
            let other_connections = diagram
                .connections
                .iter()
                .filter(|c| {
                    (c.origin_id == node.id() || c.target_id == node.id())
                        && !(c.kind == "state" && c.target_id == node.id())
                })
                .count();
            if other_connections > 0 {
                out.push(format!(
                    "endCondition '{}' has {other_connections} non-activator connections; no other connections are allowed",
                    node.id()
                ));
            }
        }
        if let Node::Register(register) = node {
            let input_letters = register_inputs
                .get(node.id())
                .cloned()
                .unwrap_or_else(BTreeSet::new);
            if input_letters.is_empty() {
                out.push(format!(
                    "register '{}' has no input state connections; at least one is required",
                    node.id()
                ));
            }
            let output_count = register_outputs.get(node.id()).copied().unwrap_or(0);
            if output_count == 0 {
                out.push(format!(
                    "register '{}' has no output activator state connections; at least one is required",
                    node.id()
                ));
            }
            match parse_register_formula_vars(&register.formula) {
                Ok(vars) => {
                    for missing in vars.difference(&input_letters) {
                        out.push(format!(
                            "register '{}': formula references undeclared input letter '{}'",
                            node.id(),
                            missing
                        ));
                    }
                    for unused in input_letters.difference(&vars) {
                        out.push(format!(
                            "register '{}': input letter '{}' is not referenced by formula",
                            node.id(),
                            unused
                        ));
                    }
                }
                Err(e) => out.push(format!("register '{}': invalid formula: {e}", node.id())),
            }
        }
    }

    for id in duplicate_node_ids {
        out.push(format!("node id '{id}' is duplicated"));
    }

    for id in duplicate_connection_ids {
        out.push(format!("connection id '{id}' is duplicated"));
    }

    for (pool_id, count) in outbound_pulls {
        if count > 1 {
            out.push(format!(
                "pool '{pool_id}' has {count} outbound pull resource connections; at most one is allowed"
            ));
        }
    }

    for (pool_id, count) in inbound_to_capacity_pool {
        if count > 1 {
            out.push(format!(
                "capacity pool '{pool_id}' has {count} inbound resource connections; at most one is allowed in M1"
            ));
        }
    }

    for (converter_id, count) in converter_inbound {
        if count != 1 {
            out.push(format!(
                "converter '{converter_id}' has {count} inbound resource connections; exactly one pool-to-converter input is required"
            ));
        }
    }

    for (converter_id, count) in converter_outbound {
        if count != 1 {
            out.push(format!(
                "converter '{converter_id}' has {count} outbound resource connections; exactly one converter-to-pool output is required"
            ));
        }
    }

    for (delay_id, count) in delay_inbound {
        if count != 1 {
            out.push(format!(
                "delay '{delay_id}' has {count} inbound resource connections; exactly one pool-to-delay input is required"
            ));
        }
    }

    for (delay_id, count) in delay_outbound {
        if count != 1 {
            out.push(format!(
                "delay '{delay_id}' has {count} outbound resource connections; exactly one delay-to-pool output is required"
            ));
        }
    }

    out
}

fn dice_label_requires_default_die(label: &str) -> bool {
    let Some(d_pos) = label.find('D') else {
        return false;
    };
    label[d_pos + 1..].is_empty()
}

fn is_dice_label(label: &str) -> bool {
    label.contains('D')
}

fn is_condition_label(label: &str) -> bool {
    for op in ["==", "!=", ">=", "<=", ">", "<", "="] {
        if let Some(rest) = label.strip_prefix(op) {
            return is_canonical_non_negative_integer(rest);
        }
    }
    is_canonical_non_negative_integer(label)
}

fn is_modifier_label(label: &str) -> bool {
    let Some(rest) = label.strip_prefix(['+', '-']) else {
        return false;
    };
    if rest.is_empty() {
        return true;
    }
    let (numerator, denominator) = match rest.split_once('/') {
        Some((numerator, denominator)) => (numerator, Some(denominator)),
        None => (rest, None),
    };
    is_canonical_non_negative_integer(numerator)
        && denominator.is_none_or(is_canonical_positive_integer)
}

fn is_trigger_label(label: &str) -> bool {
    matches!(label, "*" | "!")
}

fn is_register_input_label(label: &str) -> bool {
    register_input_letter(label).is_some()
}

fn register_input_letter(label: &str) -> Option<char> {
    let mut chars = label.chars();
    let letter = chars.next()?;
    if chars.next().is_none() && letter.is_ascii_lowercase() {
        Some(letter)
    } else {
        None
    }
}

fn is_passive_activation(mode: Option<&str>) -> bool {
    matches!(mode, Some("passive"))
}

fn is_integer_modifier_label(label: &str) -> bool {
    is_modifier_label(label) && !label.contains('/')
}

fn is_canonical_non_negative_integer(value: &str) -> bool {
    match value.as_bytes() {
        b"0" => true,
        [first, rest @ ..] if (b'1'..=b'9').contains(first) => {
            rest.iter().all(|b| b.is_ascii_digit())
        }
        _ => false,
    }
}

fn is_canonical_positive_integer(value: &str) -> bool {
    match value.as_bytes() {
        [first, rest @ ..] if (b'1'..=b'9').contains(first) => {
            rest.iter().all(|b| b.is_ascii_digit())
        }
        _ => false,
    }
}

fn parse_register_formula_vars(formula: &str) -> Result<BTreeSet<char>, String> {
    let mut parser = FormulaParser::new(formula);
    parser.parse_vars()
}

struct FormulaParser<'a> {
    input: &'a str,
    pos: usize,
    vars: BTreeSet<char>,
}

impl<'a> FormulaParser<'a> {
    fn new(input: &'a str) -> Self {
        Self {
            input,
            pos: 0,
            vars: BTreeSet::new(),
        }
    }

    fn parse_vars(&mut self) -> Result<BTreeSet<char>, String> {
        self.skip_ws();
        if self.at_end() {
            return Err("empty formula".to_string());
        }
        self.parse_term()?;
        loop {
            self.skip_ws();
            if self.at_end() {
                return Ok(std::mem::take(&mut self.vars));
            }
            if !self.consume_keyword("and") {
                return Err(format!("expected 'and' at byte {}", self.pos));
            }
            self.skip_ws();
            if self.at_end() {
                return Err("expected comparison after 'and'".to_string());
            }
            self.parse_term()?;
        }
    }

    fn parse_term(&mut self) -> Result<(), String> {
        self.skip_ws();
        let Some(var) = self.peek_char() else {
            return Err("expected variable".to_string());
        };
        if !var.is_ascii_lowercase() {
            return Err(format!(
                "expected single-letter variable at byte {}",
                self.pos
            ));
        }
        self.pos += var.len_utf8();
        if self.peek_char().is_some_and(|c| c.is_ascii_alphabetic()) {
            return Err(format!(
                "variables must be single lowercase letters at byte {}",
                self.pos
            ));
        }
        self.vars.insert(var);

        self.skip_ws();
        if self.consume_op().is_none() {
            return Err(format!("expected comparison operator at byte {}", self.pos));
        }

        self.skip_ws();
        let start = self.pos;
        if self.peek_char() == Some('-') {
            self.pos += 1;
        }
        while self.peek_char().is_some_and(|c| c.is_ascii_digit()) {
            self.pos += 1;
        }
        let literal = &self.input[start..self.pos];
        if !is_canonical_signed_integer(literal) {
            return Err(format!("invalid integer literal at byte {start}"));
        }
        Ok(())
    }

    fn consume_op(&mut self) -> Option<&'static str> {
        for op in ["==", "!=", ">=", "<=", ">", "<"] {
            if self.input[self.pos..].starts_with(op) {
                self.pos += op.len();
                return Some(op);
            }
        }
        None
    }

    fn consume_keyword(&mut self, keyword: &str) -> bool {
        if self.input[self.pos..].starts_with(keyword) {
            self.pos += keyword.len();
            true
        } else {
            false
        }
    }

    fn skip_ws(&mut self) {
        while self.peek_char().is_some_and(char::is_whitespace) {
            self.pos += self.peek_char().unwrap().len_utf8();
        }
    }

    fn peek_char(&self) -> Option<char> {
        self.input[self.pos..].chars().next()
    }

    fn at_end(&self) -> bool {
        self.pos >= self.input.len()
    }
}

fn is_canonical_signed_integer(value: &str) -> bool {
    if let Some(rest) = value.strip_prefix('-') {
        is_canonical_positive_integer(rest)
    } else {
        is_canonical_non_negative_integer(value)
    }
}

/// Layer 3: fixture self-consistency rules.
fn fixture_rule_violations(fx: &Fixture) -> Vec<String> {
    let mut out = Vec::new();

    // Rule 3: supported mode + mode-specific iterations.
    match fx.run.mode.as_str() {
        "quick" => {
            if fx.run.iterations.is_some() {
                out.push(
                    "rule 3: run.iterations is forbidden when run.mode is \"quick\"".to_string(),
                );
            }
        }
        "multiple" => match fx.run.iterations {
            Some(1..) => {}
            Some(0) => out.push(
                "rule 3: run.iterations must be >= 1 when run.mode is \"multiple\"".to_string(),
            ),
            None => out.push(
                "rule 3: run.iterations is required when run.mode is \"multiple\"".to_string(),
            ),
        },
        _ => {
            out.push(format!(
                "rule 3: run.mode must be \"quick\" or \"multiple\", got \"{}\"",
                fx.run.mode
            ));
        }
    }

    let expected_len: u64 = fx.run.steps.saturating_add(1);
    let chart_keys = chart_keys(&fx.diagram);
    let has_end_condition = diagram_has_end_condition(&fx.diagram);
    let end_condition_ids = end_condition_ids(&fx.diagram);

    if let Some(id) = fx.expect.end_condition_id.as_deref() {
        if !end_condition_ids.contains(id) {
            out.push(format!(
                "expect.endConditionId '{id}' does not name an existing endCondition node"
            ));
        }
    }

    match fx.run.mode.as_str() {
        "quick" => {
            if fx.expect.batch.is_some() {
                out.push(
                    "rule 3: expect.batch is forbidden when run.mode is \"quick\"".to_string(),
                );
            }
            match &fx.expect.series {
                Some(series) => validate_quick_series(
                    &mut out,
                    series,
                    &chart_keys,
                    &fx.diagram,
                    expected_len,
                    has_end_condition,
                ),
                None => out.push(
                    "rule 3: expect.series is required when run.mode is \"quick\"".to_string(),
                ),
            }
        }
        "multiple" => {
            if has_end_condition {
                out.push(
                    "rule 3: run.mode \"multiple\" with endCondition nodes is out of scope"
                        .to_string(),
                );
            }
            if fx.expect.end_condition_id.is_some() {
                out.push(
                    "rule 3: expect.endConditionId is forbidden when run.mode is \"multiple\""
                        .to_string(),
                );
            }
            if fx.expect.series.is_some() {
                out.push(
                    "rule 3: expect.series is forbidden when run.mode is \"multiple\"".to_string(),
                );
            }
            match (&fx.expect.batch, fx.run.iterations) {
                (Some(batch), Some(iterations)) if iterations >= 1 => validate_batch(
                    &mut out,
                    batch,
                    iterations,
                    &chart_keys,
                    &fx.diagram,
                    expected_len,
                ),
                (Some(batch), _) => validate_batch(
                    &mut out,
                    batch,
                    batch.iterations,
                    &chart_keys,
                    &fx.diagram,
                    expected_len,
                ),
                (None, _) => out.push(
                    "rule 3: expect.batch is required when run.mode is \"multiple\"".to_string(),
                ),
            }
        }
        _ => {}
    }

    out
}

fn chart_keys(diagram: &Diagram) -> BTreeSet<&str> {
    diagram
        .nodes
        .iter()
        .filter(|n| n.show_in_chart())
        .map(Node::id)
        .collect()
}

fn diagram_has_end_condition(diagram: &Diagram) -> bool {
    diagram
        .nodes
        .iter()
        .any(|n| matches!(n, Node::EndCondition(_)))
}

fn end_condition_ids(diagram: &Diagram) -> BTreeSet<&str> {
    diagram
        .nodes
        .iter()
        .filter(|n| matches!(n, Node::EndCondition(_)))
        .map(Node::id)
        .collect()
}

fn validate_quick_series(
    out: &mut Vec<String>,
    series: &BTreeMap<String, Vec<Value>>,
    chart_keys: &BTreeSet<&str>,
    diagram: &Diagram,
    expected_len: u64,
    allow_shorter: bool,
) {
    let series_keys: BTreeSet<&str> = series.keys().map(String::as_str).collect();
    validate_key_set(
        out,
        "expect.series",
        &series_keys,
        chart_keys,
        diagram,
        "rule 1",
    );

    for (node_id, arr) in series {
        validate_series_row(
            out,
            "series",
            node_id,
            arr,
            diagram,
            expected_len,
            allow_shorter,
        );
    }
}

fn validate_batch(
    out: &mut Vec<String>,
    batch: &Batch,
    run_iterations: u64,
    chart_keys: &BTreeSet<&str>,
    diagram: &Diagram,
    expected_len: u64,
) {
    if batch.iterations != run_iterations {
        out.push(format!(
            "rule 3: expect.batch.iterations {} != run.iterations {run_iterations}",
            batch.iterations
        ));
    }

    let series_keys: BTreeSet<&str> = batch.series.keys().map(String::as_str).collect();
    validate_key_set(
        out,
        "expect.batch.series",
        &series_keys,
        chart_keys,
        diagram,
        "rule 1",
    );

    let stats_keys: BTreeSet<&str> = batch.stats.keys().map(String::as_str).collect();
    validate_key_set(
        out,
        "expect.batch.stats",
        &stats_keys,
        chart_keys,
        diagram,
        "rule 1",
    );

    for (node_id, matrix) in &batch.series {
        if matrix.len() as u64 != run_iterations {
            out.push(format!(
                "rule 2: batch series '{node_id}' has {} rows, expected run.iterations = {run_iterations}",
                matrix.len()
            ));
        }
        for (row_index, row) in matrix.iter().enumerate() {
            validate_series_row(
                out,
                &format!("batch series row {row_index}"),
                node_id,
                row,
                diagram,
                expected_len,
                false,
            );
        }
    }

    for (node_id, stats) in &batch.stats {
        validate_stat_array(out, node_id, "min", &stats.min, expected_len);
        validate_stat_array(out, node_id, "max", &stats.max, expected_len);
        validate_stat_array(out, node_id, "sum", &stats.sum, expected_len);
        validate_float_stat_array(out, node_id, "mean", &stats.mean, expected_len);
        validate_float_stat_array(out, node_id, "median", &stats.median, expected_len);
        validate_float_stat_array(out, node_id, "std", &stats.std, expected_len);
    }
}

fn validate_key_set(
    out: &mut Vec<String>,
    label: &str,
    actual_keys: &BTreeSet<&str>,
    chart_keys: &BTreeSet<&str>,
    diagram: &Diagram,
    rule: &str,
) {
    for missing in chart_keys.difference(actual_keys) {
        out.push(format!(
            "{rule}: node '{missing}' has showInChart:true but no {label} entry"
        ));
    }
    for extra in actual_keys.difference(chart_keys) {
        let why = match diagram.nodes.iter().find(|n| n.id() == *extra) {
            None => "references no node".to_string(),
            Some(_) => "references a node that is not showInChart:true".to_string(),
        };
        out.push(format!("{rule}: {label} key '{extra}' {why}"));
    }
}

fn validate_series_row(
    out: &mut Vec<String>,
    label: &str,
    node_id: &str,
    arr: &[Value],
    diagram: &Diagram,
    expected_len: u64,
    allow_shorter: bool,
) {
    // Rule 2: each ordinary series length == run.steps + 1. End-conditioned
    // quick fixtures may stop early after recording the terminating step.
    let actual_len = arr.len() as u64;
    if allow_shorter {
        if actual_len == 0 || actual_len > expected_len {
            out.push(format!(
                "rule 2: {label} '{node_id}' has {} entries, expected 1..={expected_len} for an end-conditioned run",
                arr.len()
            ));
        }
    } else if actual_len != expected_len {
        out.push(format!(
            "rule 2: {label} '{node_id}' has {} entries, expected run.steps+1 = {expected_len}",
            arr.len()
        ));
    }

    // Rule 4: every series value is a non-negative integer.
    for (i, v) in arr.iter().enumerate() {
        if !is_non_negative_integer(v) {
            out.push(format!(
                "rule 4: {label} '{node_id}'[{i}] = {v} is not a non-negative integer"
            ));
        }
    }

    // Rule 5: series[node][0] equals that node's initial held-resource count.
    // Only compares when series[0] is a valid non-negative integer (so a rule-4
    // failure isn't double-reported here). i128 comparison spans the full u64
    // baseline range without the as_i64 truncation skip.
    if let Some(node) = diagram.nodes.iter().find(|n| n.id() == node_id) {
        if let Some(initial) = node.initial_count() {
            if let Some(first) = arr.first().and_then(Value::as_u64) {
                if i128::from(first) != i128::from(initial) {
                    out.push(format!(
                        "rule 5: {label} '{node_id}'[0] = {first} != initial held count {initial}"
                    ));
                }
            }
        }
    }
}

fn validate_stat_array(
    out: &mut Vec<String>,
    node_id: &str,
    stat_name: &str,
    arr: &[Value],
    expected_len: u64,
) {
    if arr.len() as u64 != expected_len {
        out.push(format!(
            "rule 2: batch stats '{node_id}.{stat_name}' has {} entries, expected run.steps+1 = {expected_len}",
            arr.len()
        ));
    }
    for (i, v) in arr.iter().enumerate() {
        if !is_non_negative_integer(v) {
            out.push(format!(
                "rule 4: batch stats '{node_id}.{stat_name}'[{i}] = {v} is not a non-negative integer"
            ));
        }
    }
}

fn validate_float_stat_array(
    out: &mut Vec<String>,
    node_id: &str,
    stat_name: &str,
    arr: &[Value],
    expected_len: u64,
) {
    if arr.len() as u64 != expected_len {
        out.push(format!(
            "rule 2: batch stats '{node_id}.{stat_name}' has {} entries, expected run.steps+1 = {expected_len}",
            arr.len()
        ));
    }
    for (i, v) in arr.iter().enumerate() {
        if !is_non_negative_finite_number(v) {
            out.push(format!(
                "rule 4: batch stats '{node_id}.{stat_name}'[{i}] = {v} is not a non-negative finite number"
            ));
        }
    }
}

/// A JSON value is a non-negative integer iff it is an integer number with no
/// fractional part and value >= 0. (`as_u64` rejects negatives, fractions, and
/// non-numbers; booleans are not JSON numbers.)
fn is_non_negative_integer(v: &Value) -> bool {
    v.as_u64().is_some()
}

fn is_non_negative_finite_number(v: &Value) -> bool {
    v.as_f64().is_some_and(|n| n.is_finite() && n >= 0.0)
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

    const MULTIPLE_FIXED: &str = include_str!("../../../fixtures/monte-carlo-fixed-rate.json");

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
        // Point originId at the pool itself; pool-to-pool is valid only when it
        // is not a self-loop.
        let f = GOLDEN.replace(r#""originId": "src""#, r#""originId": "pool""#);
        assert_violates(&f, "self-loop");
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
    fn multiple_fixture_with_all_six_stats_is_valid() {
        assert_valid(MULTIPLE_FIXED);
    }

    #[test]
    fn rule2_wrong_float_stat_length() {
        let f = MULTIPLE_FIXED.replace(r#""mean": [0, 2, 4, 6]"#, r#""mean": [0, 2, 4]"#);
        assert_violates(&f, "rule 2");
    }

    #[test]
    fn rule4_negative_float_stat() {
        let f = MULTIPLE_FIXED.replace(r#""mean": [0, 2, 4, 6]"#, r#""mean": [0, -2.5, 4, 6]"#);
        assert_violates(&f, "non-negative finite number");
    }

    #[test]
    fn rule4_non_finite_float_stat() {
        let f = MULTIPLE_FIXED.replace(r#""mean": [0, 2, 4, 6]"#, r#""mean": [0, 1e999, 4, 6]"#);
        assert_violates(&f, "invalid JSON");
    }

    #[test]
    fn rule4_integer_stats_reject_float_token() {
        let f = MULTIPLE_FIXED.replace(r#""sum": [0, 8, 16, 24]"#, r#""sum": [0.0, 8, 16, 24]"#);
        assert_violates(&f, "non-negative integer");
    }

    #[test]
    fn referential_target_must_be_pool() {
        // Point targetId at the source itself; self-loops are rejected before
        // endpoint-pair checks.
        let f = GOLDEN.replace(r#""targetId": "pool""#, r#""targetId": "src""#);
        assert_violates(&f, "self-loop");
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
        // Schema-valid structure, but the pull is a degenerate self-loop.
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
        assert_violates(diagram, "self-loop");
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
        assert_violates(diagram, "only valid for pull");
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

    #[test]
    fn bare_valid_pool_to_pool_pull_diagram() {
        let diagram = r#"{
          "version": 1,
          "nodes": [
            { "id": "pool_a", "type": "pool", "showInChart": true, "resources": { "default": 3 } },
            { "id": "pool_b", "type": "pool", "showInChart": true, "resources": { "default": 0 } }
          ],
          "connections": [
            { "id": "pull", "kind": "resource", "originId": "pool_a", "targetId": "pool_b", "label": "all" }
          ]
        }"#;
        assert_valid(diagram);
    }

    #[test]
    fn at_most_one_outbound_pull_connection_per_pool() {
        let diagram = r#"{
          "version": 1,
          "nodes": [
            { "id": "pool", "type": "pool", "showInChart": true, "resources": { "default": 3 } },
            { "id": "target_a", "type": "pool", "resources": { "default": 0 } },
            { "id": "target_b", "type": "pool", "resources": { "default": 0 } }
          ],
          "connections": [
            { "id": "pull_a", "kind": "resource", "originId": "pool", "targetId": "target_a", "label": "1" },
            { "id": "pull_b", "kind": "resource", "originId": "pool", "targetId": "target_b", "label": "1" }
          ]
        }"#;
        assert_violates(diagram, "outbound pull");
    }

    #[test]
    fn initial_resources_must_not_exceed_capacity() {
        let diagram = r#"{
          "version": 1,
          "nodes": [
            { "id": "pool", "type": "pool", "resources": { "default": 4 }, "capacity": 3 }
          ],
          "connections": []
        }"#;
        assert_violates(diagram, "exceed capacity");
    }

    #[test]
    fn capacity_pool_allows_at_most_one_inbound_connection() {
        let diagram = r#"{
          "version": 1,
          "nodes": [
            { "id": "src_a", "type": "source", "activationMode": "automatic" },
            { "id": "src_b", "type": "source", "activationMode": "automatic" },
            { "id": "pool", "type": "pool", "resources": { "default": 0 }, "capacity": 3 }
          ],
          "connections": [
            { "id": "fill_a", "kind": "resource", "originId": "src_a", "targetId": "pool", "label": "1" },
            { "id": "fill_b", "kind": "resource", "originId": "src_b", "targetId": "pool", "label": "1" }
          ]
        }"#;
        assert_violates(diagram, "inbound resource connections");
    }

    #[test]
    fn bare_dice_label_requires_default_die() {
        let diagram = r#"{
          "version": 1,
          "nodes": [
            { "id": "src", "type": "source", "activationMode": "automatic" },
            { "id": "pool", "type": "pool", "showInChart": true, "resources": { "default": 0 } }
          ],
          "connections": [
            { "id": "fill", "kind": "resource", "originId": "src", "targetId": "pool", "label": "2D" }
          ]
        }"#;
        assert_violates(diagram, "requires diagram.defaultDie");
    }

    #[test]
    fn bare_dice_label_accepts_default_die() {
        let diagram = r#"{
          "version": 1,
          "defaultDie": 6,
          "nodes": [
            { "id": "src", "type": "source", "activationMode": "automatic" },
            { "id": "pool", "type": "pool", "showInChart": true, "resources": { "default": 0 } }
          ],
          "connections": [
            { "id": "fill", "kind": "resource", "originId": "src", "targetId": "pool", "label": "2D" }
          ]
        }"#;
        assert_valid(diagram);
    }

    #[test]
    fn pool_to_source_activator_is_valid() {
        let diagram = r#"{
          "version": 1,
          "nodes": [
            { "id": "ctrl", "type": "pool", "resources": { "default": 0 } },
            { "id": "src", "type": "source", "activationMode": "automatic" },
            { "id": "out", "type": "pool", "showInChart": true, "resources": { "default": 0 } }
          ],
          "connections": [
            { "id": "act", "kind": "state", "originId": "ctrl", "targetId": "src", "label": ">=1" },
            { "id": "fill", "kind": "resource", "originId": "src", "targetId": "out", "label": "1" }
          ]
        }"#;
        assert_valid(diagram);
    }

    #[test]
    fn pool_to_drain_activator_is_valid() {
        let diagram = r#"{
          "version": 1,
          "nodes": [
            { "id": "ctrl", "type": "pool", "resources": { "default": 0 } },
            { "id": "tank", "type": "pool", "showInChart": true, "resources": { "default": 3 } },
            { "id": "drain", "type": "drain", "activationMode": "automatic" }
          ],
          "connections": [
            { "id": "act", "kind": "state", "originId": "ctrl", "targetId": "drain", "label": ">=1" },
            { "id": "empty", "kind": "resource", "originId": "tank", "targetId": "drain", "label": "1" }
          ]
        }"#;
        assert_valid(diagram);
    }

    #[test]
    fn multiple_activators_into_one_source_are_valid() {
        let diagram = r#"{
          "version": 1,
          "nodes": [
            { "id": "a", "type": "pool", "resources": { "default": 0 } },
            { "id": "b", "type": "pool", "resources": { "default": 0 } },
            { "id": "tap", "type": "source", "activationMode": "automatic" },
            { "id": "out", "type": "pool", "showInChart": true, "resources": { "default": 0 } }
          ],
          "connections": [
            { "id": "act_a", "kind": "state", "originId": "a", "targetId": "tap", "label": ">=1" },
            { "id": "act_b", "kind": "state", "originId": "b", "targetId": "tap", "label": ">=2" },
            { "id": "fill", "kind": "resource", "originId": "tap", "targetId": "out", "label": "1" }
          ]
        }"#;
        assert_valid(diagram);
    }

    #[test]
    fn activator_origin_must_be_pool() {
        let diagram = r#"{
          "version": 1,
          "nodes": [
            { "id": "gate", "type": "source", "activationMode": "automatic" },
            { "id": "tap", "type": "source", "activationMode": "automatic" },
            { "id": "out", "type": "pool", "showInChart": true, "resources": { "default": 0 } }
          ],
          "connections": [
            { "id": "act", "kind": "state", "originId": "gate", "targetId": "tap", "label": ">=1" },
            { "id": "fill", "kind": "resource", "originId": "tap", "targetId": "out", "label": "1" }
          ]
        }"#;
        assert_violates(diagram, "activator origins must be pool nodes");
    }

    #[test]
    fn activator_target_must_be_source_drain_or_end_condition() {
        let diagram = r#"{
          "version": 1,
          "nodes": [
            { "id": "ctrl", "type": "pool", "resources": { "default": 0 } },
            { "id": "target", "type": "pool", "showInChart": true, "resources": { "default": 0 } }
          ],
          "connections": [
            { "id": "act", "kind": "state", "originId": "ctrl", "targetId": "target", "label": ">=1" }
          ]
        }"#;
        assert_violates(diagram, "must be a modifier label");
    }

    #[test]
    fn state_label_must_be_condition_for_activators() {
        let diagram = r#"{
          "version": 1,
          "nodes": [
            { "id": "ctrl", "type": "pool", "resources": { "default": 0 } },
            { "id": "tap", "type": "source", "activationMode": "automatic" },
            { "id": "out", "type": "pool", "showInChart": true, "resources": { "default": 0 } }
          ],
          "connections": [
            { "id": "act", "kind": "state", "originId": "ctrl", "targetId": "tap", "label": "1..3" },
            { "id": "fill", "kind": "resource", "originId": "tap", "targetId": "out", "label": "1" }
          ]
        }"#;
        assert_violates(diagram, "schema");
    }

    #[test]
    fn duplicate_node_ids_are_invalid() {
        let diagram = r#"{
          "version": 1,
          "nodes": [
            { "id": "dup", "type": "source", "activationMode": "automatic" },
            { "id": "dup", "type": "pool", "showInChart": true, "resources": { "default": 0 } }
          ],
          "connections": []
        }"#;
        assert_violates(diagram, "node id 'dup' is duplicated");
    }

    #[test]
    fn duplicate_connection_ids_are_invalid() {
        let diagram = r#"{
          "version": 1,
          "nodes": [
            { "id": "src_a", "type": "source", "activationMode": "automatic" },
            { "id": "src_b", "type": "source", "activationMode": "automatic" },
            { "id": "pool", "type": "pool", "showInChart": true, "resources": { "default": 0 } }
          ],
          "connections": [
            { "id": "dup", "kind": "resource", "originId": "src_a", "targetId": "pool", "label": "1" },
            { "id": "dup", "kind": "resource", "originId": "src_b", "targetId": "pool", "label": "1" }
          ]
        }"#;
        assert_violates(diagram, "connection id 'dup' is duplicated");
    }
}
