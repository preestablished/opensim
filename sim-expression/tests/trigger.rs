//! Integration tests for the public `evaluate_trigger` API.
//!
//! These exercise the crate exactly as a downstream consumer (`sim-engine`)
//! would: through the frozen public surface only. `sim-expression` classifies a
//! trigger label as forward or reverse; downstream engine code applies firing
//! semantics.

use sim_expression::{
    evaluate_condition, evaluate_flow_rate, evaluate_modifier, evaluate_trigger, Environment,
    FlowRate, LabelError, Rng, TriggerKind,
};

struct TestEnv;

impl Environment for TestEnv {
    fn node_value(&self, _id: &str) -> Option<f64> {
        None
    }

    fn default_die(&self) -> Option<u32> {
        None
    }
}

struct NoRng;

impl Rng for NoRng {
    fn next_u64(&mut self) -> u64 {
        0
    }
}

fn eval_flow(label: &str) -> Result<FlowRate, LabelError> {
    evaluate_flow_rate(label, &TestEnv, &mut NoRng)
}

#[test]
fn trigger_labels_classify_direction() {
    assert_eq!(evaluate_trigger("*"), Ok(TriggerKind::Forward));
    assert_eq!(evaluate_trigger("!"), Ok(TriggerKind::Reverse));
}

#[test]
fn trigger_labels_accept_surrounding_whitespace() {
    assert_eq!(evaluate_trigger(" \t*\n "), Ok(TriggerKind::Forward));
    assert_eq!(
        evaluate_trigger("\u{00A0}!\u{2003}"),
        Ok(TriggerKind::Reverse)
    );
}

#[test]
fn malformed_triggers_are_parse_errors() {
    for label in [
        "", " ", "**", "!!", "!=", "*1", "1*", "x", "20%", "1|3", "(*)",
    ] {
        assert!(
            matches!(evaluate_trigger(label), Err(LabelError::Parse(_))),
            "expected trigger Parse error for {label:?}"
        );
    }
}

#[test]
fn trigger_rejects_flow_rate_condition_and_modifier_labels() {
    for label in [
        "0", "3", "all", "D6", ">=3", "==3", "!=", "+", "-", "+1", "-1", "+1/3", "-2/4",
    ] {
        assert!(
            matches!(evaluate_trigger(label), Err(LabelError::Parse(_))),
            "expected trigger Parse error for {label:?}"
        );
    }
}

#[test]
fn existing_contexts_reject_trigger_labels() {
    for label in ["*", "!"] {
        assert!(
            matches!(eval_flow(label), Err(LabelError::Parse(_))),
            "expected flow-rate Parse error for {label:?}"
        );
        assert!(
            matches!(evaluate_condition(label, 3), Err(LabelError::Parse(_))),
            "expected condition Parse error for {label:?}"
        );
        assert!(
            matches!(evaluate_modifier(label), Err(LabelError::Parse(_))),
            "expected modifier Parse error for {label:?}"
        );
    }
}

#[test]
fn trigger_kind_derives_behave_publicly() {
    let forward = TriggerKind::Forward;
    assert_eq!(forward, forward.clone());
    assert_ne!(forward, TriggerKind::Reverse);
    assert_eq!(format!("{forward:?}"), "Forward");
}
