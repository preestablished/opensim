//! The evaluator and the public [`evaluate_flow_rate`] entry point.
//!
//! This module ties the pipeline together: it parses the [`token`](crate::token)
//! stream into an [`ast`](crate::ast) node and evaluates that node to a
//! [`FlowRate`]. [`evaluate_flow_rate`] is the crate's single public entry point
//! — the frozen API `sim-engine` links against.
//!
//! # Flow-rate semantics
//!
//! - An absent, empty, or whitespace-only label evaluates to the default rate
//!   `1` (per `04-connections.md`).
//! - A fixed non-negative integer literal evaluates to that `i64`.
//! - A dice label (`D`, `Dx`, `yD`, `yDx`) rolls from the injected [`Rng`] and
//!   evaluates to the summed [`FlowRate::Fixed`] result. Bare `D`/`yD` resolves
//!   its face count from [`Environment::default_die`].
//! - The exact lowercase `all` keyword evaluates to [`FlowRate::All`].
//! - Anything else is a [`LabelError`]: malformed input and more-than-one
//!   flow-rate form are [`LabelError::Parse`]; integer/dice magnitudes that
//!   overflow or invalid die face counts are [`LabelError::OutOfRange`].
//!
//! ## Which error variants are reachable now
//!
//! The error model defines three variants, but current flow-rate evaluation only
//! *produces* two of them. Because the tokenizer has narrow grammar knowledge,
//! every unrecognized character — a sign (`-3`), a percent/interval marker
//! (`20%`), an operator, or an invalid `all` casing/identifier form — is a
//! generic [`LabelError::Parse`], not a form-specific error. This is deliberate:
//! the bootstrap spec forbids *half-parsing* deferred forms just to label them.
//! Consequently:
//!
//! - [`LabelError::OutOfRange`] is reached by integer/dice magnitude overflow,
//!   invalid zero-sided dice, and bare dice labels without a configured default
//!   die.
//! - [`LabelError::UnsupportedForm`] is defined for the frozen API but is **not
//!   produced** by current flow-rate evaluation; it is reserved for later
//!   milestones that recognize a specific deferred form and reject it by name.
//!
//! # Determinism
//!
//! Evaluation is deterministic given the injected [`Environment`] and [`Rng`]
//! stream. Fixed-integer and `all` forms read neither input and consume no RNG
//! draws. Dice forms draw from the RNG; bare dice forms also read the
//! environment's default die.
//!
use crate::ast::Expr;
use crate::env::Environment;
use crate::error::LabelError;
use crate::rng::Rng;
use crate::token::{tokenize, Token};

/// A classified resource flow-rate label.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum FlowRate {
    /// A fixed non-negative integer flow rate.
    Fixed(i64),
    /// Saturate to all resources available at the engine call site.
    All,
}

/// Evaluate a connection `label` into its flow rate.
///
/// This is the frozen public entry point. See the [module docs](self) for the
/// full flow-rate semantics and error behavior.
///
/// `env` and `rng` are part of the frozen signature. Fixed-integer and `all`
/// forms ignore them; dice forms use `rng`, and bare `D`/`yD` also use
/// `env.default_die()`.
///
/// # Examples
///
/// ```
/// use sim_expression::{evaluate_flow_rate, Environment, FlowRate, Rng};
///
/// // A downstream caller supplies its own Environment and Rng. Current
/// // Fixed-integer and all forms read neither; dice forms read from rng.
/// struct NoEnv;
/// impl Environment for NoEnv {
///     fn node_value(&self, _id: &str) -> Option<f64> { None }
///     fn default_die(&self) -> Option<u32> { None }
/// }
/// struct NoRng;
/// impl Rng for NoRng {
///     fn next_u64(&mut self) -> u64 { 0 }
/// }
///
/// let mut rng = NoRng;
/// assert_eq!(evaluate_flow_rate("13", &NoEnv, &mut rng), Ok(FlowRate::Fixed(13)));
/// assert_eq!(evaluate_flow_rate("", &NoEnv, &mut rng), Ok(FlowRate::Fixed(1))); // absent -> default 1
/// assert_eq!(evaluate_flow_rate("all", &NoEnv, &mut rng), Ok(FlowRate::All));
/// assert_eq!(evaluate_flow_rate("D6", &NoEnv, &mut rng), Ok(FlowRate::Fixed(1)));
/// ```
pub fn evaluate_flow_rate(
    label: &str,
    env: &impl Environment,
    rng: &mut impl Rng,
) -> Result<FlowRate, LabelError> {
    let tokens = tokenize(label)?;
    let expr = parse(&tokens)?;
    eval(&expr, env, rng)
}

/// Parse a token slice into the flow-rate AST.
///
/// An empty slice (absent/empty/whitespace-only label) yields the default rate.
/// Exactly one integer token yields that fixed rate; exactly one dice token
/// yields that dice form; exactly one `all` token yields the all-resource form.
/// More than one token means trailing junk or multiple values, which the
/// single-rate grammar rejects.
fn parse(tokens: &[Token]) -> Result<Expr, LabelError> {
    match tokens {
        [] => Ok(Expr::FixedRate(1)),
        // The tokenizer only produces non-negative integers (it does not
        // tokenize a sign), so `n >= 0` holds by construction here.
        [Token::Integer(n)] => Ok(Expr::FixedRate(*n)),
        [Token::Dice { count, sides }] => Ok(Expr::Dice {
            count: *count,
            sides: *sides,
        }),
        [Token::All] => Ok(Expr::All),
        _ => Err(LabelError::Parse(format!(
            "expected a single flow-rate form, found {} tokens",
            tokens.len()
        ))),
    }
}

/// Evaluate an AST node to its flow rate.
fn eval(expr: &Expr, env: &impl Environment, rng: &mut impl Rng) -> Result<FlowRate, LabelError> {
    match *expr {
        Expr::FixedRate(n) => Ok(FlowRate::Fixed(n)),
        Expr::Dice { count, sides } => {
            let faces = sides
                .or_else(|| env.default_die())
                .ok_or_else(|| LabelError::OutOfRange("no default die configured".to_string()))?;
            if faces == 0 {
                return Err(LabelError::OutOfRange(
                    "a die needs at least 1 face".to_string(),
                ));
            }

            let mut sum = 0_i64;
            for _ in 0..count {
                let roll = roll(rng, faces) as i64;
                sum = sum.saturating_add(roll);
            }
            Ok(FlowRate::Fixed(sum))
        }
        Expr::All => Ok(FlowRate::All),
    }
}

fn roll(rng: &mut impl Rng, faces: u32) -> u64 {
    let n = u64::from(faces);
    let rem = ((u64::MAX % n) + 1) % n;
    loop {
        let x = rng.next_u64();
        if x <= u64::MAX - rem {
            return (x % n) + 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TestEnv;
    impl Environment for TestEnv {
        fn node_value(&self, _id: &str) -> Option<f64> {
            None
        }
        fn default_die(&self) -> Option<u32> {
            None
        }
    }

    /// A counting RNG so tests can observe whether evaluation drew from it.
    struct CountingRng {
        draws: u64,
    }
    impl Rng for CountingRng {
        fn next_u64(&mut self) -> u64 {
            self.draws += 1;
            self.draws
        }
    }

    fn eval_label(label: &str) -> Result<FlowRate, LabelError> {
        evaluate_flow_rate(label, &TestEnv, &mut CountingRng { draws: 0 })
    }

    #[test]
    fn absent_or_empty_label_defaults_to_one() {
        assert_eq!(eval_label(""), Ok(FlowRate::Fixed(1)));
        assert_eq!(eval_label("   "), Ok(FlowRate::Fixed(1)));
        assert_eq!(eval_label("\t\n"), Ok(FlowRate::Fixed(1)));
    }

    #[test]
    fn fixed_integer_evaluates_to_itself() {
        assert_eq!(eval_label("0"), Ok(FlowRate::Fixed(0)));
        // An explicit "1" yields the same value as the absent-label default;
        // the equivalence is deliberate (both are Fixed(1) at the API boundary).
        assert_eq!(eval_label("1"), Ok(FlowRate::Fixed(1)));
        assert_eq!(eval_label("2"), Ok(FlowRate::Fixed(2)));
        assert_eq!(eval_label("13"), Ok(FlowRate::Fixed(13)));
        assert_eq!(eval_label("  13  "), Ok(FlowRate::Fixed(13)));
    }

    #[test]
    fn lowercase_all_evaluates_to_all_flow_rate() {
        assert_eq!(eval_label("all"), Ok(FlowRate::All));
        assert_eq!(eval_label(" all "), Ok(FlowRate::All));
    }

    #[test]
    fn i64_max_flows_through_public_api_and_one_past_overflows() {
        // Pin the overflow boundary at the public surface, not just the lexer.
        assert_eq!(
            eval_label("9223372036854775807"),
            Ok(FlowRate::Fixed(i64::MAX))
        );
        assert!(matches!(
            eval_label("9223372036854775808"),
            Err(LabelError::OutOfRange(_))
        ));
    }

    #[test]
    fn garbage_and_trailing_junk_are_parse_errors() {
        assert!(matches!(eval_label("12x"), Err(LabelError::Parse(_))));
        assert!(matches!(eval_label("abc"), Err(LabelError::Parse(_))));
        // More than one integer (single-rate grammar).
        assert!(matches!(eval_label("1 2"), Err(LabelError::Parse(_))));
        for bad in ["all 1", "1 all", "all all", "allx"] {
            assert!(
                matches!(eval_label(bad), Err(LabelError::Parse(_))),
                "expected Parse for {bad:?}"
            );
        }
    }

    #[test]
    fn negative_and_deferred_forms_are_parse_errors() {
        // Signs and deferred forms are not tokenized, so they surface as generic
        // Parse errors rather than OutOfRange/UnsupportedForm.
        for bad in ["-3", "20%", "1|3", "2*3", "1:2"] {
            assert!(
                matches!(eval_label(bad), Err(LabelError::Parse(_))),
                "expected Parse for {bad:?}"
            );
        }
    }

    #[test]
    fn all_keyword_is_lowercase_only() {
        for bad in ["All", "ALL"] {
            assert!(
                matches!(eval_label(bad), Err(LabelError::Parse(_))),
                "expected Parse for {bad:?}"
            );
        }
    }

    #[test]
    fn integer_overflow_is_out_of_range() {
        assert!(matches!(
            eval_label("99999999999999999999"),
            Err(LabelError::OutOfRange(_))
        ));
    }

    #[test]
    fn fixed_and_all_evaluation_do_not_draw_rng() {
        // Same deterministic label evaluates identically regardless of RNG state...
        let mut rng_a = CountingRng { draws: 0 };
        let mut rng_b = CountingRng { draws: 1_000 };
        assert_eq!(
            evaluate_flow_rate("7", &TestEnv, &mut rng_a),
            evaluate_flow_rate("7", &TestEnv, &mut rng_b)
        );
        assert_eq!(
            evaluate_flow_rate("all", &TestEnv, &mut rng_a),
            Ok(FlowRate::All)
        );
        // ...and the RNG is never drawn from by deterministic forms.
        assert_eq!(rng_a.draws, 0);
        assert_eq!(rng_b.draws, 1_000);
    }

    #[test]
    fn explicit_dice_rolls_from_rng() {
        let mut rng = CountingRng { draws: 0 };
        assert_eq!(
            evaluate_flow_rate("D6", &TestEnv, &mut rng),
            Ok(FlowRate::Fixed(2))
        );
        assert_eq!(rng.draws, 1);
    }

    #[test]
    fn bare_dice_uses_default_die() {
        struct SixSidedEnv;
        impl Environment for SixSidedEnv {
            fn node_value(&self, _id: &str) -> Option<f64> {
                None
            }
            fn default_die(&self) -> Option<u32> {
                Some(6)
            }
        }

        let mut rng = CountingRng { draws: 0 };
        assert_eq!(
            evaluate_flow_rate("D", &SixSidedEnv, &mut rng),
            Ok(FlowRate::Fixed(2))
        );
        assert_eq!(
            evaluate_flow_rate("2D", &SixSidedEnv, &mut rng),
            Ok(FlowRate::Fixed(7))
        );
        assert_eq!(rng.draws, 3);
    }

    #[test]
    fn invalid_dice_faces_are_out_of_range() {
        assert!(matches!(eval_label("D"), Err(LabelError::OutOfRange(_))));
        assert!(matches!(eval_label("D0"), Err(LabelError::OutOfRange(_))));
    }
}
