//! The abstract syntax tree.
//!
//! The AST is the intermediate representation between the [`token`](crate::token)izer
//! and the [`eval`](crate::eval)uator. It is an internal implementation detail
//! of the pipeline — the crate's public contract is the
//! [`evaluate_flow_rate`](crate::eval) entry point, not this tree — so the AST
//! type is `pub(crate)` rather than part of the frozen public surface. The
//! `ast` module itself stays `pub` only so the crate-level documentation can
//! link to it alongside `token` and `eval`; it intentionally exposes no public
//! items.
//!
//! # Additive growth
//!
//! Milestone 1 has exactly **one** node kind: a fixed non-negative integer flow
//! rate. Later grammar forms (dice, intervals, multipliers, percentages,
//! conditions, ranges, modifiers, triggers, function calls) are added as *new*
//! `Expr` variants without changing the public evaluation API. No placeholder
//! variants for those deferred forms exist now.

/// A parsed label expression.
///
/// In Milestone 1 the only variant is a fixed integer flow rate; the enum grows
/// additively as later forms land.
// `dead_code` is allowed because the parser/evaluator that constructs `Expr`
// lands in a later task (tokenizer sim-expression-0y6, then the evaluator).
// Remove this allow once the evaluator consumes the AST in non-test code.
#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Expr {
    /// A fixed non-negative integer flow rate, e.g. `0`, `2`, `13`.
    ///
    /// The value is non-negative by construction: it is produced by parsing a
    /// run of digits, and the parser rejects out-of-range magnitudes with a
    /// [`LabelError`](crate::LabelError). Evaluation returns it directly as the
    /// flow rate.
    FixedRate(i64),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixed_rate_derives_behave() {
        let a = Expr::FixedRate(13);
        assert_eq!(a, a.clone());
        assert_ne!(Expr::FixedRate(13), Expr::FixedRate(0));
        // Debug is available (used in evaluator error context / test failures).
        assert_eq!(format!("{:?}", Expr::FixedRate(2)), "FixedRate(2)");
    }
}
