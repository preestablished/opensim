//! End-condition label resolution.
//!
//! State activator connections carry comparison labels like `>=5`. The
//! expression crate owns that grammar; the engine only converts committed pool
//! values into the integer shape expected by `sim_expression` and wraps errors
//! with engine-specific context.

use sim_expression::evaluate_condition;

use crate::error::EngineError;

/// Resolve a state activator condition against a committed pool value.
pub fn resolve_condition(label: &str, value: u64) -> Result<bool, EngineError> {
    let value = i64::try_from(value).unwrap_or(i64::MAX);
    evaluate_condition(label, value).map_err(EngineError::Condition)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_comparisons_against_pool_value() {
        assert!(resolve_condition(">=3", 4).unwrap());
        assert!(!resolve_condition("<3", 4).unwrap());
        assert!(resolve_condition("4", 4).unwrap());
    }

    #[test]
    fn malformed_label_is_a_condition_error() {
        let err = resolve_condition("D", 4).unwrap_err();
        assert!(matches!(err, EngineError::Condition(_)), "got: {err:?}");
    }
}
