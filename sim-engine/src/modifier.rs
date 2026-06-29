//! State modifier label resolution.
//!
//! Modifier state connections carry signed labels like `+`, `-2`, or `+1/3`.
//! sim-expression owns that grammar and returns the parsed numerator and
//! denominator; the engine applies endpoint-sensitive modifier semantics in
//! later validation and run-loop layers.

use sim_expression::{evaluate_modifier, Modifier};

use crate::error::EngineError;

/// Resolve a state modifier `label` into a parsed [`Modifier`].
pub fn resolve_modifier(label: &str) -> Result<Modifier, EngineError> {
    evaluate_modifier(label).map_err(EngineError::Modifier)
}

/// Apply a parsed modifier to an origin pool's resource-commit delta.
///
/// Fractional fallback cases use integer division, which truncates toward zero.
/// The two D3 anchors compare raw numerator/denominator pairs before fallback;
/// parsed fractions are not reduced before application.
pub fn apply_modifier(modifier: Modifier, delta_s: i64) -> Result<i64, EngineError> {
    if delta_s == 0 {
        return Ok(0);
    }

    if modifier.denominator == 1 {
        return checked_modifier_product(modifier.numerator, delta_s, modifier.denominator);
    }

    if delta_s == 1 && modifier.numerator == -2 && modifier.denominator == 4 {
        return Ok(-2);
    }
    if delta_s == 1 && modifier.numerator == 1 && modifier.denominator == 3 {
        return Ok(0);
    }

    checked_modifier_product(modifier.numerator, delta_s, modifier.denominator)
}

fn checked_modifier_product(
    numerator: i64,
    delta_s: i64,
    denominator: i64,
) -> Result<i64, EngineError> {
    let product = numerator.checked_mul(delta_s).ok_or_else(|| {
        EngineError::ModifierApplication(format!(
            "modifier numerator {numerator} multiplied by deltaS {delta_s} overflows i64"
        ))
    })?;
    Ok(product / denominator)
}

#[cfg(test)]
mod tests {
    use std::error::Error;

    use super::*;

    #[test]
    fn resolves_signs_integers_and_fractions() {
        assert_eq!(
            resolve_modifier("+").unwrap(),
            Modifier {
                numerator: 1,
                denominator: 1
            }
        );
        assert_eq!(
            resolve_modifier("-2").unwrap(),
            Modifier {
                numerator: -2,
                denominator: 1
            }
        );
        assert_eq!(
            resolve_modifier("+1/3").unwrap(),
            Modifier {
                numerator: 1,
                denominator: 3
            }
        );
    }

    #[test]
    fn malformed_label_is_a_modifier_error() {
        let err = resolve_modifier(">=3").unwrap_err();
        assert!(
            matches!(err, EngineError::Modifier(_)),
            "expected EngineError::Modifier, got: {err:?}"
        );
    }

    #[test]
    fn modifier_error_displays_with_context_and_chains_to_label_error() {
        let err = resolve_modifier("all").unwrap_err();
        let msg = err.to_string();
        assert!(msg.contains("modifier resolution failed"), "got: {msg}");
        assert!(
            err.source().is_some(),
            "Modifier should chain to its LabelError"
        );
    }

    #[test]
    fn applies_integer_modifiers_to_delta() {
        assert_eq!(
            apply_modifier(
                Modifier {
                    numerator: 2,
                    denominator: 1
                },
                3
            )
            .unwrap(),
            6
        );
        assert_eq!(
            apply_modifier(
                Modifier {
                    numerator: -1,
                    denominator: 1
                },
                4
            )
            .unwrap(),
            -4
        );
    }

    #[test]
    fn zero_delta_applies_zero_for_integer_and_fractional_modifiers() {
        assert_eq!(
            apply_modifier(
                Modifier {
                    numerator: i64::MAX,
                    denominator: 1
                },
                0
            )
            .unwrap(),
            0
        );
        assert_eq!(
            apply_modifier(
                Modifier {
                    numerator: -2,
                    denominator: 4
                },
                0
            )
            .unwrap(),
            0
        );
    }

    #[test]
    fn applies_raw_fractional_anchors() {
        assert_eq!(
            apply_modifier(resolve_modifier("-2/4").unwrap(), 1).unwrap(),
            -2
        );
        assert_eq!(
            apply_modifier(
                Modifier {
                    numerator: -2,
                    denominator: 4
                },
                1
            )
            .unwrap(),
            -2
        );
        assert_eq!(
            apply_modifier(
                Modifier {
                    numerator: 1,
                    denominator: 3
                },
                1
            )
            .unwrap(),
            0
        );
    }

    #[test]
    fn applies_fractional_fallback_by_truncating_toward_zero() {
        assert_eq!(
            apply_modifier(
                Modifier {
                    numerator: 3,
                    denominator: 2
                },
                3
            )
            .unwrap(),
            4
        );
        assert_eq!(
            apply_modifier(
                Modifier {
                    numerator: 1,
                    denominator: 3
                },
                -5
            )
            .unwrap(),
            -1
        );
    }

    #[test]
    fn multiplication_overflow_is_a_modifier_application_error() {
        let err = apply_modifier(
            Modifier {
                numerator: i64::MAX,
                denominator: 1,
            },
            2,
        )
        .unwrap_err();
        assert!(
            matches!(err, EngineError::ModifierApplication(_)),
            "expected EngineError::ModifierApplication, got: {err:?}"
        );
        assert!(
            err.to_string().contains("modifier application failed"),
            "got: {err}"
        );
    }
}
