//! Integration tests for activator condition labels at the public API boundary.
//!
//! `sim-expression` owns the condition-label grammar. Downstream engine code
//! owns diagram endpoint semantics: which pool state is observed, whether the
//! target is a source or drain, conjunction across multiple activators, and how
//! an inhibited node affects resource movement.

use sim_expression::{evaluate_condition, LabelError};

fn all_activators_pass(bindings: &[(&str, i64)]) -> Result<bool, LabelError> {
    bindings.iter().try_fold(true, |all_pass, (label, value)| {
        evaluate_condition(label, *value).map(|passes| all_pass && passes)
    })
}

#[test]
fn source_activator_labels_gate_against_supplied_pool_snapshot_value() {
    // Mirrors the sim-spec activator-source-threshold fixture label. The engine
    // decides that this state connection targets a source and supplies the
    // origin pool's start-of-step snapshot as `value`.
    assert_eq!(evaluate_condition(">=4", 3), Ok(false));
    assert_eq!(evaluate_condition(">=4", 4), Ok(true));
}

#[test]
fn drain_activator_labels_use_the_same_condition_semantics() {
    // Mirrors the sim-spec activator-drain-gate fixture label. The condition
    // parser does not distinguish source and drain targets.
    assert_eq!(evaluate_condition(">=3", 2), Ok(false));
    assert_eq!(evaluate_condition(">=3", 3), Ok(true));
}

#[test]
fn multiple_source_activators_can_be_conjoined_by_the_caller() {
    // Mirrors the sim-spec activator-conjunction labels. Conjunction is a
    // downstream firing rule built from independent condition evaluations.
    assert_eq!(all_activators_pass(&[(">=2", 2), (">=4", 3)]), Ok(false));
    assert_eq!(all_activators_pass(&[(">=2", 2), (">=4", 4)]), Ok(true));
}

#[test]
fn malformed_source_or_drain_activator_labels_are_condition_errors() {
    for label in ["D6", "all", "+1", "-", "*", "1/3"] {
        assert!(
            matches!(evaluate_condition(label, 3), Err(LabelError::Parse(_))),
            "expected activator condition Parse error for {label:?}"
        );
    }
}
