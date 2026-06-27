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
//! The current AST has a fixed non-negative integer flow-rate node, a dice
//! flow-rate node, and the resource-connection `all` flow-rate node. Later
//! grammar forms (intervals, multipliers, percentages, conditions, ranges,
//! modifiers, triggers, function calls) are added as *new* `Expr` variants
//! without changing the public evaluation API. No placeholder variants for
//! those deferred forms exist now.

/// A parsed label expression.
///
/// The enum grows additively as later forms land.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Expr {
    /// A fixed non-negative integer flow rate, e.g. `0`, `2`, `13`.
    ///
    /// The value is non-negative by construction: it is produced by parsing a
    /// run of digits, and the parser rejects out-of-range magnitudes with a
    /// [`LabelError`](crate::LabelError). Evaluation returns it directly as the
    /// flow rate.
    FixedRate(i64),
    /// Dice flow-rate form, e.g. `D`, `D6`, `2D`, `2D6`.
    ///
    /// `sides == None` represents a bare `D`/`yD` whose face count is resolved
    /// from the injected environment at evaluation time.
    Dice { count: u32, sides: Option<u32> },
    /// The lowercase `all` flow-rate form.
    All,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixed_rate_derives_behave() {
        let a = Expr::FixedRate(13);
        assert_eq!(a, a.clone());
        assert_ne!(Expr::FixedRate(13), Expr::FixedRate(0));
        assert_ne!(
            Expr::FixedRate(13),
            Expr::Dice {
                count: 1,
                sides: Some(6)
            }
        );
        assert_ne!(Expr::FixedRate(13), Expr::All);
        // Debug is available (used in evaluator error context / test failures).
        assert_eq!(format!("{:?}", Expr::FixedRate(2)), "FixedRate(2)");
        assert_eq!(
            format!(
                "{:?}",
                Expr::Dice {
                    count: 2,
                    sides: Some(6)
                }
            ),
            "Dice { count: 2, sides: Some(6) }"
        );
        assert_eq!(format!("{:?}", Expr::All), "All");
    }
}
