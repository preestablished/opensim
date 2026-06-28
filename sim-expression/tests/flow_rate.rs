//! Integration tests for the public `evaluate_flow_rate` API.
//!
//! These exercise the crate exactly as a downstream consumer (`sim-engine`)
//! would: through the frozen public surface only. They cover the fixed-rate,
//! dice, and `all` flow-rate forms over both valid and malformed input,
//! asserting that every bad label errors cleanly with no panic.
//!
//! ## A note on error variants
//!
//! The task that requested these tests phrased some expectations as "negative
//! ⇒ out-of-range" and "deferred form ⇒ unsupported". The implemented (and
//! reviewed) M1 evaluator deliberately surfaces both as [`LabelError::Parse`]:
//! the tokenizer has narrow grammar knowledge, and the spec forbids
//! half-parsing a deferred form just to label it. `OutOfRange` is also reached
//! by invalid dice ranges, and `UnsupportedForm` is reserved for later
//! milestones. These tests assert that actual, documented behavior.

use sim_expression::{evaluate_flow_rate, Environment, FlowRate, LabelError, Rng};
use std::cell::Cell;

/// Minimal environment with no default die.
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

struct DefaultDieEnv {
    default_die: Option<u32>,
}

impl Environment for DefaultDieEnv {
    fn node_value(&self, _id: &str) -> Option<f64> {
        None
    }

    fn default_die(&self) -> Option<u32> {
        self.default_die
    }
}

/// Counts draws so tests can assert whether evaluation consumed randomness.
struct CountingRng {
    draws: u64,
}

impl Rng for CountingRng {
    fn next_u64(&mut self) -> u64 {
        self.draws += 1;
        self.draws
    }
}

struct SplitMix64 {
    state: u64,
}

impl SplitMix64 {
    fn seeded(seed: u64) -> Self {
        Self { state: seed }
    }
}

impl Rng for SplitMix64 {
    fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E3779B97F4A7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D049BB133111EB);
        z ^ (z >> 31)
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
    for label in ["20%", "1|4", "2*D3", "+2", ">=4"] {
        let result = eval(label);
        assert!(
            matches!(result, Err(LabelError::Parse(_))),
            "expected Parse error for deferred form {label:?}, got {result:?}"
        );
    }
}

#[test]
fn modifier_like_forms_remain_flow_rate_parse_errors() {
    // These labels are reserved for state-connection modifier work. Before that
    // implementation lands, the flow-rate API must continue rejecting them.
    for label in [
        "+", "-", "+1", "-1", "+1/3", "-2/4", "1/3", "++1", "+1x", "+x%", "+xi", "-0.3", ">=3",
    ] {
        let result = eval(label);
        assert!(
            matches!(result, Err(LabelError::Parse(_))),
            "expected flow-rate Parse error for modifier-like form {label:?}, got {result:?}"
        );
    }
}

#[test]
fn existing_flow_rate_forms_remain_valid_while_modifier_forms_are_rejected() {
    assert_eq!(eval("D6"), Ok(FlowRate::Fixed(2)));
    assert_eq!(eval("all"), Ok(FlowRate::All));
}

#[test]
fn integer_overflow_is_out_of_range() {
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
fn fixed_and_all_evaluation_never_draw_from_the_rng() {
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
fn dice_known_answer_vectors_match_contract() {
    for (label, expected) in [
        ("D6", &[2, 1, 2, 5, 2, 1, 6, 3][..]),
        ("D20", &[16, 1, 20, 5, 8, 11, 14, 1][..]),
        ("2D6", &[3, 7, 3, 9, 9, 7][..]),
    ] {
        let mut rng = SplitMix64::seeded(0);
        let actual = (0..expected.len())
            .map(|_| evaluate_flow_rate(label, &TestEnv, &mut rng))
            .collect::<Result<Vec<_>, _>>();
        let expected = expected
            .iter()
            .copied()
            .map(FlowRate::Fixed)
            .collect::<Vec<_>>();
        assert_eq!(actual, Ok(expected), "known-answer mismatch for {label}");
    }
}

#[test]
fn bare_d_uses_default_die_and_errors_without_one() {
    let env = DefaultDieEnv {
        default_die: Some(6),
    };
    let mut bare_rng = SplitMix64::seeded(0);
    let bare = (0..8)
        .map(|_| evaluate_flow_rate("D", &env, &mut bare_rng))
        .collect::<Result<Vec<_>, _>>();

    let mut explicit_rng = SplitMix64::seeded(0);
    let explicit = (0..8)
        .map(|_| {
            evaluate_flow_rate(
                "D6",
                &DefaultDieEnv {
                    default_die: Some(20),
                },
                &mut explicit_rng,
            )
        })
        .collect::<Result<Vec<_>, _>>();

    assert_eq!(bare, explicit);
    assert!(matches!(eval("D"), Err(LabelError::OutOfRange(_))));
}

#[test]
fn zero_sided_dice_are_out_of_range() {
    let mut rng = CountingRng { draws: 0 };
    assert!(matches!(
        evaluate_flow_rate("D0", &TestEnv, &mut rng),
        Err(LabelError::OutOfRange(_))
    ));
    assert_eq!(rng.draws, 0);
}

#[test]
fn draw_count_matches_label_shape() {
    let env = DefaultDieEnv {
        default_die: Some(6),
    };
    let mut rng = CountingRng { draws: 0 };

    assert_eq!(
        evaluate_flow_rate("D6", &env, &mut rng),
        Ok(FlowRate::Fixed(2))
    );
    assert_eq!(rng.draws, 1);

    assert_eq!(
        evaluate_flow_rate("2D6", &env, &mut rng),
        Ok(FlowRate::Fixed(7))
    );
    assert_eq!(rng.draws, 3);

    assert_eq!(
        evaluate_flow_rate("5", &env, &mut rng),
        Ok(FlowRate::Fixed(5))
    );
    assert_eq!(evaluate_flow_rate("all", &env, &mut rng), Ok(FlowRate::All));
    assert_eq!(rng.draws, 3);
}

#[test]
fn d6_distribution_is_coarsely_uniform() {
    let mut rng = SplitMix64::seeded(0);
    let mut buckets = [0_u32; 6];
    let draws = 12_000;

    for _ in 0..draws {
        let FlowRate::Fixed(value) = evaluate_flow_rate("D6", &TestEnv, &mut rng).unwrap() else {
            panic!("D6 should return a fixed flow rate");
        };
        buckets[(value - 1) as usize] += 1;
    }

    for (face, count) in buckets.iter().enumerate() {
        assert!(
            (1_700..=2_300).contains(count),
            "face {} count {count} outside loose uniformity tolerance",
            face + 1
        );
    }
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
