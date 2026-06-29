//! Integration tests for the public `evaluate_formula` API.
//!
//! These exercise passive-register formulas through the frozen public surface.
//! The engine binds each single-letter input variable to an input origin; from
//! this crate's perspective the letter is the node id passed to `Environment`.

use sim_expression::{
    evaluate_condition, evaluate_flow_rate, evaluate_formula, evaluate_modifier, evaluate_trigger,
    Environment, FlowRate, LabelError, Rng,
};

struct FormulaEnv {
    values: &'static [(&'static str, f64)],
}

impl Environment for FormulaEnv {
    fn node_value(&self, id: &str) -> Option<f64> {
        self.values
            .iter()
            .find_map(|(key, value)| (*key == id).then_some(*value))
    }

    fn default_die(&self) -> Option<u32> {
        None
    }
}

struct NoEnv;

impl Environment for NoEnv {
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
    evaluate_flow_rate(label, &NoEnv, &mut NoRng)
}

fn assert_formula_parse_error(formula: &str) {
    assert!(
        matches!(evaluate_formula(formula, &NoEnv), Err(LabelError::Parse(_))),
        "expected formula Parse error for {formula:?}"
    );
}

#[test]
fn conjunction_returns_numeric_boolean() {
    assert_eq!(
        evaluate_formula(
            "a>3 and b==0",
            &FormulaEnv {
                values: &[("a", 4.0), ("b", 0.0)]
            }
        ),
        Ok(1.0)
    );
    assert_eq!(
        evaluate_formula(
            "a>3 and b==0",
            &FormulaEnv {
                values: &[("a", 4.0), ("b", 1.0)]
            }
        ),
        Ok(0.0)
    );
    assert_eq!(
        evaluate_formula(
            "a>3 and b==0",
            &FormulaEnv {
                values: &[("a", 3.0), ("b", 0.0)]
            }
        ),
        Ok(0.0)
    );
}

#[test]
fn single_term_and_equal_alias_evaluate() {
    let env = FormulaEnv {
        values: &[("a", 4.0), ("b", 0.0)],
    };

    assert_eq!(evaluate_formula("a>3", &env), Ok(1.0));
    assert_eq!(evaluate_formula("b=0", &env), Ok(1.0));
    assert_eq!(evaluate_formula("b==0", &env), Ok(1.0));
    assert_eq!(evaluate_formula("a<4", &env), Ok(0.0));
}

#[test]
fn truncates_variable_values_toward_zero_at_comparison_point() {
    let env = FormulaEnv {
        values: &[("a", 3.9), ("b", -1.9)],
    };

    assert_eq!(evaluate_formula("a==3", &env), Ok(1.0));
    assert_eq!(evaluate_formula("a>3", &env), Ok(0.0));
    assert_eq!(evaluate_formula("b<0", &env), Ok(1.0));
}

#[test]
fn whitespace_is_skipped_between_formula_tokens() {
    let env = FormulaEnv {
        values: &[("a", 4.0), ("b", 0.0)],
    };

    assert_eq!(
        evaluate_formula(" \ta \n > \u{00A0}3 and b == 0 ", &env),
        Ok(1.0)
    );
}

#[test]
fn malformed_formula_labels_are_parse_errors() {
    for formula in [
        "",
        " ",
        "a",
        "and",
        "a>3andb==0",
        "a>3 and",
        "and a>3",
        "a>3 b==0",
        "ab>3",
        "a>=x",
        "a>3 or b==0",
    ] {
        assert_formula_parse_error(formula);
    }
}

#[test]
fn unbound_variable_is_a_parse_error_that_names_the_letter() {
    let result = evaluate_formula(
        "a>3 and c==0",
        &FormulaEnv {
            values: &[("a", 4.0)],
        },
    );
    let Err(LabelError::Parse(message)) = result else {
        panic!("expected Parse error for unbound variable, got {result:?}");
    };
    assert!(message.contains("'c'"), "message was {message:?}");
}

#[test]
fn formula_rejects_other_context_labels() {
    for label in ["D6", "all", ">=3", "+1", "*", "0", "3"] {
        assert_formula_parse_error(label);
    }
}

#[test]
fn existing_contexts_reject_formula_labels() {
    for label in ["a>3", "a>3 and b==0", "a", "and"] {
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
        assert!(
            matches!(evaluate_trigger(label), Err(LabelError::Parse(_))),
            "expected trigger Parse error for {label:?}"
        );
    }
}
