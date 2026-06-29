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
}
