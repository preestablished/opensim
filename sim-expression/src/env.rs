//! The injected [`Environment`] interface.
//!
//! `Environment` is how a label/expression evaluation reaches the surrounding
//! simulation state it may depend on: the current value of a referenced node
//! and the diagram's default die. It is always *injected* into evaluation —
//! never a global — so evaluation stays pure with respect to its inputs and
//! fully testable with a hand-built environment.
//!
//! Milestone 1's only label form (a fixed integer literal) reads neither of
//! these, so this trait is unused at runtime in M1. It is defined now because
//! it is part of the frozen public API surface `sim-engine` links against, so
//! that later forms (node-value references, the bare-`D` default die) slot in
//! without an API change.

/// Read-only access to the simulation state a label evaluation may reference.
///
/// Implementations are expected to read from the start-of-step snapshot the
/// engine evaluates against, so that all evaluations within a step observe a
/// consistent view.
///
/// # Additive growth
///
/// Later milestones extend this surface by *adding* methods (for example, the
/// register-formula milestone binds input letters `a`/`b`/`c` to node
/// references) rather than renaming these. To preserve dyn-compatibility for a
/// possible future `&dyn Environment` consumer, any added method that is
/// generic over a type parameter must carry a `where Self: Sized` bound. Thread
/// bounds for a future parallel Monte Carlo engine (`E: Environment + Sync`)
/// belong at the driver's use-site, not as supertraits here.
pub trait Environment {
    /// The current value of the node identified by `id`, or `None` if no such
    /// node is in scope for this evaluation.
    ///
    /// The value is returned at **full precision** (`f64`). Integer-valued
    /// nodes — pools, sources, drains, converters, traders, delays, queues —
    /// hold exact resource counts, which `f64` represents exactly within the
    /// simulation's range. A **register**, however, may compute a non-integer
    /// value (e.g. via `divide`, `sqrt`, `mean`); per the numeric-coercion rule
    /// in `05-labels-and-expressions.md`, such a value is kept at full precision
    /// here and truncated toward zero only at the point of use — for a flow-rate
    /// label that point is [`evaluate_flow_rate`](crate::eval), which returns a
    /// [`FlowRate`](crate::FlowRate). Exposing `i64` here would truncate
    /// prematurely and diverge from the spec for register-reference forms.
    ///
    /// `id` is the node identifier as it appears in a label; its concrete
    /// spelling is the engine's concern, so it is passed as a string slice to
    /// keep this frozen signature independent of the engine's internal id type.
    /// Unused in M1.
    fn node_value(&self, id: &str) -> Option<f64>;

    /// The diagram's default die, as a face count (e.g. `Some(6)` means a bare
    /// `D` in a label rolls `1..=6`), or `None` if the diagram defines no
    /// default die.
    ///
    /// A face count of `Some(0)` is not a valid die; the dice form added in a
    /// later milestone rejects non-positive face counts (and a bare `D` against
    /// a `None` default die) with a [`LabelError`](crate::error). Unused in M1.
    fn default_die(&self) -> Option<u32>;
}

#[cfg(test)]
mod tests {
    use super::*;

    // Compile-time guard: `Environment` must stay object-safe (dyn-compatible)
    // so a future `&dyn Environment` consumer remains possible.
    #[allow(dead_code)]
    fn assert_object_safe(_: &dyn Environment) {}
}
