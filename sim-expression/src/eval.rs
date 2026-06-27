//! The evaluator and the public [`evaluate_flow_rate`] entry point.
//!
//! This module ties the pipeline together: it parses the [`token`](crate::token)
//! stream into an [`ast`](crate::ast) node and evaluates that node to a
//! [`FlowRate`]. [`evaluate_flow_rate`] is the crate's single public entry point
//! — the frozen API `sim-engine` links against.
//!
//! # Milestone 1 semantics
//!
//! - An absent, empty, or whitespace-only label evaluates to the default rate
//!   `1` (per `04-connections.md`).
//! - A fixed non-negative integer literal evaluates to that `i64`.
//! - Anything else is a [`LabelError`]: malformed input and more-than-one
//!   integer are [`LabelError::Parse`]; an integer magnitude that overflows
//!   `i64` is [`LabelError::OutOfRange`].
//!
//! ## Which error variants are reachable in M1
//!
//! The error model defines three variants, but M1 only *produces* two of them.
//! Because the M1 tokenizer has no grammar knowledge, every unrecognized
//! character — a sign (`-3`), a dice/percent/interval marker (`D6`, `20%`), an
//! operator — is a generic [`LabelError::Parse`], not a form-specific error.
//! This is deliberate: the bootstrap spec forbids *half-parsing* deferred forms
//! just to label them. Consequently:
//!
//! - [`LabelError::OutOfRange`] is reached only by integer overflow in M1.
//! - [`LabelError::UnsupportedForm`] is defined for the frozen API but is **not
//!   produced** in M1; it is reserved for later milestones that recognize a
//!   specific deferred form and reject it by name.
//!
//! # Determinism
//!
//! Evaluation is pure and deterministic. M1's fixed-integer form reads neither
//! the [`Environment`] nor the [`Rng`],
//! so its results are seed-independent; both are accepted only to satisfy the
//! frozen signature so that state- and randomness-bearing forms need no API
//! change later.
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
    ///
    /// Parsing this form is reserved for a later milestone; it is exposed now
    /// so downstream consumers can compile against the widened public contract.
    All,
}

/// Evaluate a connection `label` into its flow rate.
///
/// This is the frozen public entry point. See the [module docs](self) for the
/// full Milestone 1 semantics and error behavior.
///
/// `env` and `rng` are part of the frozen signature but unused by M1's
/// fixed-integer form; later grammar forms read them without changing this
/// signature.
///
/// # Examples
///
/// ```
/// use sim_expression::{evaluate_flow_rate, Environment, FlowRate, Rng};
///
/// // A downstream caller supplies its own Environment and Rng. M1's
/// // fixed-integer form reads neither, so these minimal stubs suffice.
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
/// assert!(evaluate_flow_rate("D6", &NoEnv, &mut rng).is_err());
/// ```
pub fn evaluate_flow_rate(
    label: &str,
    env: &impl Environment,
    rng: &mut impl Rng,
) -> Result<FlowRate, LabelError> {
    // M1's fixed-integer form reads neither input; bind them so the public
    // signature keeps the documented `env`/`rng` names without an unused-var
    // warning. Later forms replace this with real reads.
    let _ = (env, rng);

    let tokens = tokenize(label)?;
    let expr = parse(&tokens)?;
    Ok(eval(&expr))
}

/// Parse a token slice into the M1 AST.
///
/// An empty slice (absent/empty/whitespace-only label) yields the default rate;
/// the lexer has already stripped whitespace, so the parser never sees it.
/// Exactly one integer token yields that fixed rate. More than one token means
/// trailing junk or multiple values, which the single-rate M1 grammar rejects.
fn parse(tokens: &[Token]) -> Result<Expr, LabelError> {
    match tokens {
        [] => Ok(Expr::FixedRate(1)),
        // The tokenizer only produces non-negative integers (it does not
        // tokenize a sign), so `n >= 0` holds by construction here.
        [Token::Integer(n)] => Ok(Expr::FixedRate(*n)),
        _ => Err(LabelError::Parse(format!(
            "expected a single integer flow rate, found {} tokens",
            tokens.len()
        ))),
    }
}

/// Evaluate an AST node to its flow rate. Pure; reads no external state in M1.
fn eval(expr: &Expr) -> FlowRate {
    match *expr {
        Expr::FixedRate(n) => FlowRate::Fixed(n),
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
    }

    #[test]
    fn negative_and_deferred_forms_are_parse_errors_in_m1() {
        // Signs and deferred forms are not tokenized in M1, so they surface as
        // generic Parse errors rather than OutOfRange/UnsupportedForm.
        for bad in ["-3", "D6", "20%", "1|3", "2*3", "1:2"] {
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
    fn evaluation_is_deterministic_and_seed_independent() {
        // Same label evaluates identically regardless of RNG state...
        let mut rng_a = CountingRng { draws: 0 };
        let mut rng_b = CountingRng { draws: 1_000 };
        assert_eq!(
            evaluate_flow_rate("7", &TestEnv, &mut rng_a),
            evaluate_flow_rate("7", &TestEnv, &mut rng_b)
        );
        // ...and the RNG is never drawn from by M1's fixed-integer form.
        assert_eq!(rng_a.draws, 0);
        assert_eq!(rng_b.draws, 1_000);
    }
}
