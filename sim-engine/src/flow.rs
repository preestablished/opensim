//! Flow-rate resolution.
//!
//! A resource connection carries a `label` string (e.g. `"1"`) that encodes its
//! integer flow rate. sim-expression owns the label grammar, so [`resolve_flow_rate`]
//! does **not** parse the label here — it calls
//! [`sim_expression::evaluate_flow_rate`], passing the run's injected
//! [`Environment`] and [`Rng`]. M1's only label form is a fixed non-negative
//! integer (which reads neither the env nor the rng), but the call site passes
//! them already so later label forms (node references, dice) slot in without a
//! signature change.
//!
//! A label that sim-expression cannot resolve surfaces as
//! [`EngineError::Flow`](crate::error::EngineError::Flow) (via the
//! `From<LabelError>` impl), never as a panic. In M1 the only failure is a parse
//! error.

use sim_expression::{evaluate_flow_rate, Environment, Rng};

use crate::error::EngineError;

/// Resolve a connection's flow-rate `label` into its integer rate `r` by calling
/// sim-expression.
///
/// The returned `i64` is the rate the step loop emits per executed step. In M1
/// it is always non-negative (the schema's `label` pattern admits only
/// non-negative-integer syntax, and the fixed-integer form evaluates to `n >= 0`).
/// The type is `i64` — not `u64` — to mirror sim-expression's frozen return type
/// without a lossy/premature conversion; later register forms can legitimately
/// evaluate to a value that is truncated toward zero, and the step loop performs
/// any narrowing at the point of use. `env` and `rng` are forwarded verbatim to
/// sim-expression; M1 reads neither.
///
/// Returns [`EngineError::Flow`](crate::error::EngineError::Flow) if the label is
/// not resolvable (the `?` converts the underlying `LabelError`).
pub fn resolve_flow_rate(
    label: &str,
    env: &impl Environment,
    rng: &mut impl Rng,
) -> Result<i64, EngineError> {
    Ok(evaluate_flow_rate(label, env, rng)?)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::env::SnapshotEnv;
    use crate::error::EngineError;
    use crate::rng::SeededRng;

    /// Resolve `label` through the real injected env/rng types (M1 reads neither,
    /// but this exercises the actual call wiring the engine will use).
    fn resolve(label: &str) -> Result<i64, EngineError> {
        let snapshot: BTreeMap<String, u64> = BTreeMap::new();
        let env = SnapshotEnv::new(&snapshot);
        let mut rng = SeededRng::new(0);
        resolve_flow_rate(label, &env, &mut rng)
    }

    #[test]
    fn resolves_plain_integer_label() {
        assert_eq!(resolve("1").unwrap(), 1);
        assert_eq!(resolve("13").unwrap(), 13);
        assert_eq!(resolve("0").unwrap(), 0);
    }

    #[test]
    fn absent_label_defaults_to_one() {
        // sim-expression treats an empty/absent label as the default rate 1.
        // (M1's schema makes `label` required, so the engine never passes "";
        // this documents that flow.rs forwards the string verbatim.)
        assert_eq!(resolve("").unwrap(), 1);
    }

    #[test]
    fn malformed_label_surfaces_as_engine_error_not_panic() {
        // A dice form is unsupported in M1; sim-expression rejects it. It must
        // come back as EngineError::Flow, not a panic.
        let err = resolve("D6").unwrap_err();
        assert!(
            matches!(err, EngineError::Flow(_)),
            "expected EngineError::Flow, got: {err:?}"
        );
    }

    #[test]
    fn multi_token_label_is_a_flow_error() {
        let err = resolve("1 2").unwrap_err();
        assert!(matches!(err, EngineError::Flow(_)), "got: {err:?}");
    }

    #[test]
    fn negative_syntax_label_is_a_flow_error_not_a_negative_rate() {
        // sim-expression rejects a signed label as a parse error; it never
        // returns a negative Ok, so no negative rate can reach the step loop.
        let err = resolve("-3").unwrap_err();
        assert!(matches!(err, EngineError::Flow(_)), "got: {err:?}");
    }

    #[test]
    fn flow_error_displays_with_context_and_chains_to_label_error() {
        use std::error::Error;

        let err = resolve("nonsense").unwrap_err();
        let msg = err.to_string();
        // Engine-level context prefix...
        assert!(msg.contains("flow-rate resolution failed"), "got: {msg}");
        // ...and the wrapped LabelError is reachable as the error source.
        assert!(
            err.source().is_some(),
            "Flow should chain to its LabelError"
        );
    }
}
