//! Integration tests for the public `evaluate_modifier` API.
//!
//! These exercise the crate exactly as a downstream consumer (`sim-engine`)
//! would: through the crate-root public surface only. `sim-expression` parses a
//! signed numerator and positive denominator; downstream engine code applies the
//! modifier semantics to resources.

use sim_expression::{evaluate_modifier, LabelError, Modifier};

#[test]
fn valid_modifiers_parse_to_numerator_and_denominator() {
    for (label, expected) in [
        (
            "+",
            Modifier {
                numerator: 1,
                denominator: 1,
            },
        ),
        (
            "-",
            Modifier {
                numerator: -1,
                denominator: 1,
            },
        ),
        (
            "+7",
            Modifier {
                numerator: 7,
                denominator: 1,
            },
        ),
        (
            "-7",
            Modifier {
                numerator: -7,
                denominator: 1,
            },
        ),
        (
            "+0",
            Modifier {
                numerator: 0,
                denominator: 1,
            },
        ),
        (
            "-0",
            Modifier {
                numerator: 0,
                denominator: 1,
            },
        ),
        (
            "+2/3",
            Modifier {
                numerator: 2,
                denominator: 3,
            },
        ),
        (
            "-2/4",
            Modifier {
                numerator: -2,
                denominator: 4,
            },
        ),
        (
            "+1/3",
            Modifier {
                numerator: 1,
                denominator: 3,
            },
        ),
        (
            "+9223372036854775807",
            Modifier {
                numerator: i64::MAX,
                denominator: 1,
            },
        ),
        (
            "-9223372036854775808",
            Modifier {
                numerator: i64::MIN,
                denominator: 1,
            },
        ),
        (
            "+1/9223372036854775807",
            Modifier {
                numerator: 1,
                denominator: i64::MAX,
            },
        ),
    ] {
        assert_eq!(
            evaluate_modifier(label),
            Ok(expected),
            "modifier parse mismatch for {label:?}"
        );
    }
}

#[test]
fn malformed_modifiers_are_parse_errors() {
    for label in [
        "", " ", "\t\n", "3", "1/3", "+007", "+1/03", "+ 1", "+1 /3", "+1/ 3", "+1/0", "+/3",
        "+1/", "++1", "+1x", "+x%", "+xi", "-0.3", ">=3", "D6", "all",
    ] {
        assert!(
            matches!(evaluate_modifier(label), Err(LabelError::Parse(_))),
            "expected modifier Parse error for {label:?}"
        );
    }
}

#[test]
fn modifier_numeric_overflow_is_out_of_range() {
    for label in ["+9223372036854775808", "+1/9223372036854775808"] {
        assert!(
            matches!(evaluate_modifier(label), Err(LabelError::OutOfRange(_))),
            "expected modifier OutOfRange error for {label:?}"
        );
    }
}
