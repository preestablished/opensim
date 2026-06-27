//! Integration tests for the public `evaluate_flow_rate` API.
//!
//! These exercise the crate exactly as a downstream consumer (`sim-engine`)
//! would: through the frozen public surface only. They cover the fixed-rate and
//! `all` flow-rate forms over both valid and malformed input, asserting that
//! every bad label errors cleanly with no panic.
//!
//! ## A note on error variants
//!
//! The task that requested these tests phrased some expectations as "negative
//! ⇒ out-of-range" and "deferred form ⇒ unsupported". The implemented (and
//! reviewed) M1 evaluator deliberately surfaces both as [`LabelError::Parse`]:
//! the tokenizer has narrow grammar knowledge, and the spec forbids
//! half-parsing a deferred form just to label it. `OutOfRange` is reached only
//! by integer overflow, and `UnsupportedForm` is reserved for later milestones.
//! These tests assert that actual, documented behavior.

use sim_expression::{evaluate_flow_rate, Environment, FlowRate, LabelError, Rng};
use std::cell::Cell;

/// Minimal environment: M1's fixed-integer form reads nothing from it.
struct TestEnv;

impl Environment for TestEnv {
    fn node_value(&self, _id: &str) -> Option<f64> {
        None
    }
    fn default_die(&self) -> Option<u32> {
        None
    }
}

#[derive(Default)]
struct CountingEnv {
    reads: Cell<u64>,
}

impl Environment for CountingEnv {
    fn node_value(&self, _id: &str) -> Option<f64> {
        self.reads.set(self.reads.get() + 1);
        None
    }

    fn default_die(&self) -> Option<u32> {
        self.reads.set(self.reads.get() + 1);
        None
    }
}

/// Minimal RNG: M1 never draws from it. Counts draws so a test can assert that.
struct CountingRng {
    draws: u64,
}

impl Rng for CountingRng {
    fn next_u64(&mut self) -> u64 {
        self.draws += 1;
        self.draws
    }
}

/// Evaluate `label` through the public API with throwaway env/rng.
fn eval(label: &str) -> Result<FlowRate, LabelError> {
    evaluate_flow_rate(label, &TestEnv, &mut CountingRng { draws: 0 })
}

#[test]
fn valid_fixed_rates_evaluate_to_their_value() {
    assert_eq!(eval("0"), Ok(FlowRate::Fixed(0)));
    // Explicit "1" yields the same fixed rate as the absent-label default; observe
    // that equivalence at the public boundary too.
    assert_eq!(eval("1"), Ok(FlowRate::Fixed(1)));
    assert_eq!(eval("2"), Ok(FlowRate::Fixed(2)));
    assert_eq!(eval("13"), Ok(FlowRate::Fixed(13)));
    // Surrounding whitespace is allowed.
    assert_eq!(eval("  13  "), Ok(FlowRate::Fixed(13)));
    // Leading zeros are accepted (a pure digit run; no octal-style semantics).
    assert_eq!(eval("00"), Ok(FlowRate::Fixed(0)));
    assert_eq!(eval("013"), Ok(FlowRate::Fixed(13)));
}

#[test]
fn unicode_whitespace_is_skipped() {
    // Whitespace is Unicode `White_Space`, not only ASCII: a no-break space
    // (U+00A0) around the digits is skipped, not a parse error.
    assert_eq!(eval("\u{00A0}13\u{00A0}"), Ok(FlowRate::Fixed(13)));
}

#[test]
fn absent_empty_and_whitespace_only_default_to_one() {
    assert_eq!(eval(""), Ok(FlowRate::Fixed(1)));
    assert_eq!(eval("   "), Ok(FlowRate::Fixed(1)));
    assert_eq!(eval("\t\n "), Ok(FlowRate::Fixed(1)));
}

#[test]
fn lowercase_all_evaluates_to_all_flow_rate() {
    assert_eq!(eval("all"), Ok(FlowRate::All));
    assert_eq!(eval(" all "), Ok(FlowRate::All));
}

#[test]
fn casing_variants_of_all_are_parse_errors() {
    for label in ["All", "ALL", "aLl"] {
        assert!(
            matches!(eval(label), Err(LabelError::Parse(_))),
            "expected Parse error for casing variant {label:?}"
        );
    }
}

#[test]
fn adjacent_and_mixed_all_forms_are_parse_errors() {
    for label in ["allx", "xall", "all 1", "1 all", "all all"] {
        assert!(
            matches!(eval(label), Err(LabelError::Parse(_))),
            "expected Parse error for mixed all form {label:?}"
        );
    }
}

#[test]
fn negative_is_a_clean_parse_error() {
    // The tokenizer does not tokenize a sign, so "-1" is a parse error (not
    // out-of-range).
    assert!(matches!(eval("-1"), Err(LabelError::Parse(_))));
}

#[test]
fn non_numeric_is_a_clean_parse_error() {
    assert!(matches!(eval("abc"), Err(LabelError::Parse(_))));
}

#[test]
fn trailing_garbage_and_multiple_integers_are_parse_errors() {
    assert!(matches!(eval("2x"), Err(LabelError::Parse(_))));
    assert!(matches!(eval("13 7"), Err(LabelError::Parse(_))));
    // Interior whitespace splits into two tokens: surrounding whitespace is
    // trimmed, but a gap between digits is not — it is a hard error.
    assert!(matches!(eval("1 3"), Err(LabelError::Parse(_))));
}

#[test]
fn deferred_forms_error_rather_than_half_evaluating() {
    // Each deferred grammar form must error cleanly (no panic, no partial
    // evaluation). They are generic Parse errors.
    for label in ["D6", "20%", "1|4", "2*D3", "+2", ">=4"] {
        let result = eval(label);
        assert!(
            matches!(result, Err(LabelError::Parse(_))),
            "expected Parse error for deferred form {label:?}, got {result:?}"
        );
    }
}

#[test]
fn integer_overflow_is_out_of_range() {
    // A digit run that does not fit in i64 is the one OutOfRange case in M1.
    assert!(matches!(
        eval("99999999999999999999"),
        Err(LabelError::OutOfRange(_))
    ));
    // The exact boundary: i64::MAX parses, one past overflows.
    assert_eq!(eval("9223372036854775807"), Ok(FlowRate::Fixed(i64::MAX)));
    assert!(matches!(
        eval("9223372036854775808"),
        Err(LabelError::OutOfRange(_))
    ));
}

#[test]
fn evaluation_never_draws_from_the_rng() {
    // M1's form is seed-independent: the injected RNG is never consumed.
    let mut rng = CountingRng { draws: 0 };
    assert_eq!(
        evaluate_flow_rate("13", &TestEnv, &mut rng),
        Ok(FlowRate::Fixed(13))
    );
    assert_eq!(
        evaluate_flow_rate("", &TestEnv, &mut rng),
        Ok(FlowRate::Fixed(1))
    );
    assert_eq!(
        evaluate_flow_rate("all", &TestEnv, &mut rng),
        Ok(FlowRate::All)
    );
    assert_eq!(rng.draws, 0);
}

#[test]
fn all_classification_does_not_read_environment() {
    let env = CountingEnv::default();
    let mut rng = CountingRng { draws: 0 };

    assert_eq!(evaluate_flow_rate("all", &env, &mut rng), Ok(FlowRate::All));
    assert_eq!(env.reads.get(), 0);
    assert_eq!(rng.draws, 0);
}

#[test]
fn errors_are_displayable_and_implement_std_error() {
    // A consumer can render and box any error without matching on it.
    let err = eval("nope").unwrap_err();
    let _: &dyn std::error::Error = &err;
    assert!(!err.to_string().is_empty());
}
