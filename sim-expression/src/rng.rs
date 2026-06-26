//! The injected, seedable [`Rng`] interface.
//!
//! `Rng` abstracts the run's single pseudo-random number generator. Like
//! [`Environment`](crate::env::Environment) it is *injected* into evaluation,
//! never global, so a run is reproducible from its seed and evaluation stays
//! testable with a scripted generator.
//!
//! Milestone 1's only label form (a fixed integer literal) draws no randomness,
//! so its results are seed-independent and this trait is unused at runtime in
//! M1. It is defined now as part of the frozen public API surface so that
//! randomness-bearing forms (dice, random picks) slot in later without an API
//! change.
//!
//! # Determinism and the fixed draw order (normative)
//!
//! The engine uses a **single seedable PRNG per run**: given the same diagram
//! and seed, a run is exactly reproducible, and all carried state resets at the
//! start of each run/iteration. The concrete generator is constructed and
//! seeded by the engine once per run and passed into evaluation by mutable
//! reference; seeding is therefore the implementor's responsibility and is not
//! part of this trait (the spec pins neither a PRNG algorithm nor a seed width).
//!
//! Crucially, future forms must consume draws in a **fixed order** so the PRNG
//! stream is identical across conforming engines — not merely stable within one
//! implementation. Within a step, draws are consumed in this category order:
//!
//! 1. interval period re-rolls,
//! 2. flow-rate label evaluations,
//! 3. gate routing,
//! 4. register `random*` calls,
//!
//! and within each category in ascending `node.id` then ascending
//! `connection.id`. A single label evaluation consumes its draws left-to-right
//! across the parsed expression. Implementations of randomness-bearing forms in
//! later milestones must honor this order.

/// The run's pseudo-random number generator, injected into evaluation.
///
/// This is intentionally minimal: a single `u64` draw primitive. Later
/// milestones add higher-level conveniences (e.g. an unbiased die roll over a
/// face count) as methods with default implementations layered on `next_u64`,
/// so the frozen surface grows additively without breaking implementors. Any
/// such added method that is generic over a type parameter must carry a
/// `where Self: Sized` bound so a future `&mut dyn Rng` consumer stays valid.
/// Thread bounds for a future parallel Monte Carlo engine (`R: Rng + Send`)
/// belong at the driver's use-site, not as supertraits here.
pub trait Rng {
    /// Draw the next value from the run's PRNG stream.
    ///
    /// Callers derive the distributions they need (a die roll in `1..=n`, a
    /// uniform pick, etc.) from this primitive, using rejection sampling where
    /// an unbiased bounded range is required.
    fn next_u64(&mut self) -> u64;
}

#[cfg(test)]
mod tests {
    use super::*;

    // Compile-time guard: `Rng` must stay object-safe (dyn-compatible) so a
    // future `&mut dyn Rng` consumer remains possible.
    #[allow(dead_code)]
    fn assert_object_safe(_: &mut dyn Rng) {}
}
