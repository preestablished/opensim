//! The crate-wide public error type.
//!
//! Every fallible engine operation returns [`EngineError`]. It is re-exported
//! from the crate root (`sim_engine::EngineError`) and is the single error type
//! threaded through loading, validation, and (in later beads) flow resolution
//! and running. The variants intentionally separate the *layer* that rejected
//! the input so callers and tests can distinguish a malformed document from a
//! schema violation from a semantic (referential) rule break.
//!
//! The enum is `#[non_exhaustive]` because it is designed to grow: the flow bead
//! added the `Flow` variant and a `From<sim_expression::LabelError>` impl so a
//! failed flow-rate resolution surfaces as an `EngineError` via `?`; later beads
//! added condition and modifier variants for those label contexts.

use std::error::Error;
use std::fmt;

/// All errors the engine can produce when loading and running a diagram.
///
/// Marked `#[non_exhaustive]`: this enum is documented to grow (the flow bead
/// added `Flow`, later beads may add more), so out-of-crate matches must include
/// a wildcard arm and adding a variant is not a breaking change.
#[derive(Debug)]
#[non_exhaustive]
pub enum EngineError {
    /// The input was not valid JSON, or it was valid JSON that did not match
    /// the typed diagram model (e.g. an unknown field caught by
    /// `deny_unknown_fields`, or an out-of-range integer).
    Parse(String),
    /// The diagram failed JSON Schema validation. Carries one human-readable
    /// message per violation (the schema is checked before serde, so this is
    /// where most structural rejections surface).
    Schema(Vec<String>),
    /// The diagram was schema-valid but broke an M1 semantic rule that JSON
    /// Schema cannot express — currently endpoint pairs, endpoint-sensitive
    /// `"all"` usage, and at-most-one outbound drain connection per pool.
    /// Carries one message per violation.
    Validation(Vec<String>),
    /// A connection's flow-rate `label` could not be resolved. sim-expression
    /// owns label parsing, so this wraps the underlying
    /// [`sim_expression::LabelError`] verbatim.
    Flow(sim_expression::LabelError),
    /// A state activator condition `label` could not be resolved.
    Condition(sim_expression::LabelError),
    /// A state modifier `label` could not be resolved.
    Modifier(sim_expression::LabelError),
    /// A trigger state connection `label` could not be resolved.
    Trigger(sim_expression::LabelError),
    /// A passive register `formula` could not be resolved.
    Formula(sim_expression::LabelError),
    /// A parsed modifier could not be applied to an origin delta.
    ModifierApplication(String),
}

impl fmt::Display for EngineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            EngineError::Parse(msg) => write!(f, "parse error: {msg}"),
            EngineError::Schema(violations) => write!(
                f,
                "schema validation failed ({} violation(s)): {}",
                violations.len(),
                violations.join("; ")
            ),
            EngineError::Validation(violations) => write!(
                f,
                "diagram validation failed ({} violation(s)): {}",
                violations.len(),
                violations.join("; ")
            ),
            EngineError::Flow(e) => write!(f, "flow-rate resolution failed: {e}"),
            EngineError::Condition(e) => write!(f, "condition resolution failed: {e}"),
            EngineError::Modifier(e) => write!(f, "modifier resolution failed: {e}"),
            EngineError::Trigger(e) => write!(f, "trigger resolution failed: {e}"),
            EngineError::Formula(e) => write!(f, "formula resolution failed: {e}"),
            EngineError::ModifierApplication(msg) => {
                write!(f, "modifier application failed: {msg}")
            }
        }
    }
}

impl Error for EngineError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            // Chain to the underlying label error so callers can walk the cause.
            EngineError::Flow(e)
            | EngineError::Condition(e)
            | EngineError::Modifier(e)
            | EngineError::Trigger(e)
            | EngineError::Formula(e) => Some(e),
            _ => None,
        }
    }
}

impl From<serde_json::Error> for EngineError {
    fn from(e: serde_json::Error) -> Self {
        EngineError::Parse(e.to_string())
    }
}

impl From<sim_expression::LabelError> for EngineError {
    fn from(e: sim_expression::LabelError) -> Self {
        // Flow is the legacy/default conversion used by resolve_flow_rate.
        // Condition and modifier callers must map explicitly to preserve label context.
        EngineError::Flow(e)
    }
}
