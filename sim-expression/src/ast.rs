//! The abstract syntax tree.
//!
//! The AST is the intermediate representation between the [`token`](crate::token)izer
//! and the [`eval`](crate::eval)uator. It is an internal implementation detail
//! of the pipeline — the crate's public contract is the
//! [`evaluate_flow_rate`](crate::eval) and
//! [`evaluate_condition`](crate::eval), [`evaluate_modifier`](crate::eval),
//! [`evaluate_trigger`](crate::eval), and [`evaluate_formula`](crate::eval)
//! entry points, not this tree — so the AST
//! types are `pub(crate)` rather than part of the frozen public surface. The
//! `ast` module itself stays `pub` only so the crate-level documentation can
//! link to it alongside `token` and `eval`; it intentionally exposes no public
//! items.
//!
//! # Additive growth
//!
//! The current AST has fixed, dice, and `all` flow-rate nodes, an
//! activator-condition comparison node, a modifier node, a trigger node, and a
//! register-formula conjunction node. Later grammar forms (intervals,
//! multipliers, percentages, ranges, function
//! calls) are added as *new* `Expr` variants without changing the public
//! evaluation API. No placeholder variants for those still-deferred forms exist
//! now.

/// A condition comparison operator.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ConditionOp {
    /// Equality, produced by `==`, `=`, or a bare integer condition.
    Equal,
    /// Inequality, produced by `!=`.
    NotEqual,
    /// Greater-than-or-equal, produced by `>=`.
    GreaterOrEqual,
    /// Less-than-or-equal, produced by `<=`.
    LessOrEqual,
    /// Greater-than, produced by `>`.
    GreaterThan,
    /// Less-than, produced by `<`.
    LessThan,
}

/// A single `VAR OP INT` comparison term in a register formula.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FormulaTerm {
    /// The single-letter input variable, e.g. `a`.
    pub variable: char,
    /// The comparison operator.
    pub op: ConditionOp,
    /// The non-negative integer threshold.
    pub threshold: i64,
}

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
    /// Activator condition comparison over the origin node's current value.
    Condition {
        /// The comparison operator.
        op: ConditionOp,
        /// The non-negative integer threshold.
        threshold: i64,
    },
    /// Signed state-connection modifier.
    ///
    /// The numerator carries the sign. The denominator is always positive.
    Modifier {
        /// The signed modifier numerator.
        numerator: i64,
        /// The positive modifier denominator.
        denominator: i64,
    },
    /// State-connection trigger label.
    ///
    /// `reverse == false` is the forward `*` form. `reverse == true` is the
    /// reverse `!` form.
    Trigger { reverse: bool },
    /// Register formula: one or more comparison terms joined by `and`.
    Formula(Vec<FormulaTerm>),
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
        assert_ne!(
            Expr::FixedRate(13),
            Expr::Condition {
                op: ConditionOp::Equal,
                threshold: 13
            }
        );
        assert_ne!(
            Expr::FixedRate(13),
            Expr::Modifier {
                numerator: 13,
                denominator: 1
            }
        );
        assert_ne!(Expr::FixedRate(13), Expr::Trigger { reverse: false });
        assert_ne!(
            Expr::FixedRate(13),
            Expr::Formula(vec![FormulaTerm {
                variable: 'a',
                op: ConditionOp::GreaterThan,
                threshold: 3,
            }])
        );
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

    #[test]
    fn condition_derives_behave() {
        let condition = Expr::Condition {
            op: ConditionOp::GreaterOrEqual,
            threshold: 3,
        };
        assert_eq!(condition, condition.clone());
        assert_ne!(
            condition,
            Expr::Condition {
                op: ConditionOp::GreaterThan,
                threshold: 3,
            }
        );
        assert_ne!(
            condition,
            Expr::Condition {
                op: ConditionOp::GreaterOrEqual,
                threshold: 4,
            }
        );
        assert_eq!(
            format!("{condition:?}"),
            "Condition { op: GreaterOrEqual, threshold: 3 }"
        );
    }

    #[test]
    fn modifier_derives_behave() {
        let modifier = Expr::Modifier {
            numerator: -2,
            denominator: 4,
        };
        assert_eq!(modifier, modifier.clone());
        assert_ne!(
            modifier,
            Expr::Modifier {
                numerator: 2,
                denominator: 4,
            }
        );
        assert_ne!(
            modifier,
            Expr::Modifier {
                numerator: -2,
                denominator: 5,
            }
        );
        assert_ne!(modifier, Expr::FixedRate(2));
        assert_eq!(
            format!("{modifier:?}"),
            "Modifier { numerator: -2, denominator: 4 }"
        );
    }

    #[test]
    fn trigger_derives_behave() {
        let trigger = Expr::Trigger { reverse: false };
        assert_eq!(trigger, trigger.clone());
        assert_ne!(trigger, Expr::Trigger { reverse: true });
        assert_ne!(trigger, Expr::All);
        assert_eq!(format!("{trigger:?}"), "Trigger { reverse: false }");
    }

    #[test]
    fn formula_derives_behave() {
        let formula = Expr::Formula(vec![
            FormulaTerm {
                variable: 'a',
                op: ConditionOp::GreaterThan,
                threshold: 3,
            },
            FormulaTerm {
                variable: 'b',
                op: ConditionOp::Equal,
                threshold: 0,
            },
        ]);

        assert_eq!(formula, formula.clone());
        assert_ne!(
            formula,
            Expr::Formula(vec![FormulaTerm {
                variable: 'a',
                op: ConditionOp::GreaterThan,
                threshold: 3,
            }])
        );
        assert_eq!(
            format!("{formula:?}"),
            "Formula([FormulaTerm { variable: 'a', op: GreaterThan, threshold: 3 }, FormulaTerm { variable: 'b', op: Equal, threshold: 0 }])"
        );
    }
}
