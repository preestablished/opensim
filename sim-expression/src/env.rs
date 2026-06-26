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
/// The trait is `#[non_exhaustive]`-friendly in spirit: later milestones add
/// methods with default implementations rather than renaming these, keeping the
/// frozen surface stable.
pub trait Environment {
    /// The current value of the node identified by `id`, or `None` if no such
    /// node is in scope for this evaluation.
    ///
    /// Node values are integer resource counts (e.g. the total held by a pool).
    /// `id` is the node identifier as it appears in a label; its concrete
    /// spelling is the engine's concern, so it is passed as a string slice to
    /// keep this frozen signature independent of the engine's internal id type.
    fn node_value(&self, id: &str) -> Option<i64>;

    /// The diagram's default die, as a face count (e.g. `Some(6)` means a bare
    /// `D` in a label rolls `1..=6`), or `None` if the diagram defines no
    /// default die.
    ///
    /// Unused in M1; consumed by the dice forms in a later milestone.
    fn default_die(&self) -> Option<u32>;
}
