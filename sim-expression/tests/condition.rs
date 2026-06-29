//! Integration tests for the public `evaluate_condition` API.
//!
//! These exercise the crate exactly as a downstream consumer (`sim-engine`)
//! would: through the frozen public surface only. The condition label contains
//! the operator and threshold; the caller supplies the origin node's current
//! integer value separately.

use sim_expression::{
    evaluate_condition, evaluate_flow_rate, Environment, FlowRate, LabelError, Rng,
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
fn every_condition_operator_evaluates_against_the_supplied_value() {
    for (label, value, expected) in [
        ("==3", 3, true),
        ("==3", 2, false),
        ("=3", 3, true),
        ("=3", 2, false),
        ("3", 3, true),
        ("3", 2, false),
        ("!=3", 2, true),
        ("!=3", 3, false),
        (">=3", 3, true),
        (">=3", 2, false),
        ("<=3", 3, true),
        ("<=3", 4, false),
        (">3", 4, true),
        (">3", 3, false),
        ("<3", 2, true),
        ("<3", 3, false),
    ] {
        assert_eq!(
            evaluate_condition(label, value),
            Ok(expected),
            "condition mismatch for {label:?} against {value}"
        );
    }
}

#[test]
fn condition_whitespace_matches_label_tokenizer_rules() {
    assert_eq!(evaluate_condition(" \t>= \n 3  ", 4), Ok(true));
    assert_eq!(evaluate_condition("\u{00A0}<\u{00A0}3", 2), Ok(true));
    assert_eq!(evaluate_condition("  003  ", 3), Ok(true));
}

#[test]
fn bare_integer_is_context_sensitive() {
    assert_eq!(eval_flow("3"), Ok(FlowRate::Fixed(3)));
    assert_eq!(evaluate_condition("3", 3), Ok(true));
    assert_eq!(evaluate_condition("3", 4), Ok(false));
}

#[test]
fn flow_rate_labels_do_not_accept_condition_operators() {
    for label in ["==3", "!=3", ">=3", "<=3", ">3", "<3", "=3"] {
        assert!(
            matches!(eval_flow(label), Err(LabelError::Parse(_))),
            "expected flow-rate Parse error for {label:?}"
        );
    }
}

#[test]
fn malformed_conditions_are_parse_errors() {
    for label in [
        "", " ", ">", ">=", "==", ">=x", ">>3", "===3", "3 4", "all", "D6", "2..5", "3-6", "+",
        "-", "+1", "-1", "+3", "-3", "+1/3", "-2/4", "1/3", "++1", "+1x", "+x%", "+xi", "-0.3",
        "20%", "*", "!", "café", "12→",
    ] {
        assert!(
            matches!(evaluate_condition(label, 3), Err(LabelError::Parse(_))),
            "expected condition Parse error for {label:?}"
        );
    }
}

#[test]
fn comparison_label_remains_a_valid_condition_not_a_modifier() {
    assert_eq!(evaluate_condition(">=3", 3), Ok(true));
    assert_eq!(evaluate_condition(">=3", 2), Ok(false));
}

#[test]
fn condition_threshold_overflow_is_out_of_range() {
    assert_eq!(
        evaluate_condition("9223372036854775807", i64::MAX),
        Ok(true)
    );
    assert!(matches!(
        evaluate_condition("9223372036854775808", 0),
        Err(LabelError::OutOfRange(_))
    ));
    assert!(matches!(
        evaluate_condition(">=9223372036854775808", 0),
        Err(LabelError::OutOfRange(_))
    ));
}
