//! Typed error model for label evaluation.
//!
//! [`LabelError`] is the single error type returned from evaluation. The
//! no-panic guarantee — that every bad label resolves to an `Err(LabelError)`
//! rather than a panic — is *enforced* by the tokenizer and evaluator; this
//! module only defines the `Err` channel they return through.
//!
//! This type is part of the frozen public API surface that `sim-engine` links
//! against, so its name is stable across milestones. New variants may be
//! *added* as later grammar forms land (the enum is `#[non_exhaustive]` so that
//! growth is non-breaking for downstream consumers), but existing variants are
//! not renamed.

use std::fmt;

/// An error produced while turning a connection label into a flow rate.
///
/// The variants cover the public failure modes evaluation can produce. Each
/// carries a human-readable detail string describing the specific offending
/// input.
///
/// The detail `String` is for display only — it is **not** a stable or
/// machine-parseable field. Callers should match on the variant, not the text,
/// so the wording stays free to change. The variant set is expected to grow
/// additively as later grammar forms are implemented; the enum is
/// `#[non_exhaustive]` so adding a variant does not break downstream `match`es.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum LabelError {
    /// The label is malformed: it contains characters that do not begin any
    /// supported token, or is otherwise not a well-formed label.
    ///
    /// Example: `"12x"`, `"!!"`, `"1 2"`.
    Parse(String),

    /// The label is a syntactically-recognizable grammar form that is not yet
    /// supported — it is deferred to a later milestone rather than half-parsed.
    ///
    /// Example: dice (`"D6"`), percentages (`"20%"`), intervals. Note that this
    /// variant is **not produced by current flow-rate evaluation**: the tokenizer
    /// only recognizes integer literals and exact lowercase `all`, so other
    /// deferred forms surface as [`Parse`](LabelError::Parse) instead.
    /// `UnsupportedForm` is reserved for later milestones that recognize a
    /// specific deferred form and reject it by name.
    UnsupportedForm(String),

    /// A value was outside its permitted range — for example an integer literal
    /// whose magnitude does not fit the supported range, or (in a later
    /// milestone) a value where a non-negative rate is required.
    ///
    /// Example: a digit run larger than `i64::MAX`. Note that a signed input
    /// such as `"-3"` surfaces as [`Parse`](LabelError::Parse), not
    /// `OutOfRange`, because the tokenizer does not tokenize a sign.
    OutOfRange(String),
}

impl fmt::Display for LabelError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LabelError::Parse(detail) => write!(f, "could not parse label: {detail}"),
            LabelError::UnsupportedForm(detail) => {
                write!(f, "unsupported label form: {detail}")
            }
            LabelError::OutOfRange(detail) => write!(f, "value out of range: {detail}"),
        }
    }
}

impl std::error::Error for LabelError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_includes_variant_context_and_detail() {
        assert_eq!(
            LabelError::Parse("unexpected character 'x'".to_string()).to_string(),
            "could not parse label: unexpected character 'x'"
        );
        assert_eq!(
            LabelError::UnsupportedForm("dice form 'D6'".to_string()).to_string(),
            "unsupported label form: dice form 'D6'"
        );
        assert_eq!(
            LabelError::OutOfRange("negative rate -3".to_string()).to_string(),
            "value out of range: negative rate -3"
        );
    }

    #[test]
    fn implements_std_error() {
        // Compiles only if LabelError: std::error::Error, and is usable as a
        // boxed trait object the way sim-engine will consume it.
        fn assert_error<E: std::error::Error>(_: &E) {}
        let err = LabelError::Parse("x".to_string());
        assert_error(&err);
        let _boxed: Box<dyn std::error::Error> = Box::new(err);
    }

    #[test]
    fn clone_round_trips_equal() {
        let err = LabelError::UnsupportedForm("dice form 'D6'".to_string());
        assert_eq!(err.clone(), err);
    }

    #[test]
    fn equality_holds_for_matching_variant_and_detail() {
        assert_eq!(
            LabelError::OutOfRange("a".to_string()),
            LabelError::OutOfRange("a".to_string())
        );
        assert_ne!(
            LabelError::OutOfRange("a".to_string()),
            LabelError::Parse("a".to_string())
        );
    }
}
