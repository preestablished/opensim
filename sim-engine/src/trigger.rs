//! Trigger label resolution.
//!
//! Trigger state connections carry `*` or `!` labels. sim-expression owns that
//! grammar and returns only the trigger direction; the engine applies endpoint
//! validation and within-step firing semantics.

use sim_expression::{evaluate_trigger, TriggerKind};

use crate::error::EngineError;

/// Resolve a trigger state connection `label` into a parsed [`TriggerKind`].
pub fn resolve_trigger(label: &str) -> Result<TriggerKind, EngineError> {
    evaluate_trigger(label).map_err(EngineError::Trigger)
}

#[cfg(test)]
mod tests {
    use std::error::Error;

    use super::*;

    #[test]
    fn resolves_forward_and_reverse_triggers() {
        assert_eq!(resolve_trigger("*").unwrap(), TriggerKind::Forward);
        assert_eq!(resolve_trigger("!").unwrap(), TriggerKind::Reverse);
    }

    #[test]
    fn malformed_label_is_a_trigger_error() {
        let err = resolve_trigger(">=1").unwrap_err();
        assert!(matches!(err, EngineError::Trigger(_)), "got: {err:?}");
        assert!(err.source().is_some());
    }
}
