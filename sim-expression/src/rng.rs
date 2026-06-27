//! The injected, seedable [`Rng`] interface.
//!
//! `Rng` abstracts the run's single pseudo-random number generator. Like
//! [`Environment`](crate::env::Environment) it is *injected* into evaluation,
//! never global, so a run is reproducible from its seed and evaluation stays
//! testable with a scripted generator.
//!
//! Fixed-integer and `all` labels draw no randomness. Dice labels use this
//! trait to draw contract-pinned die rolls. It is part of the frozen public API
//! surface so that later randomness-bearing forms (random picks, probabilities)
//! slot in without an API change.
//!
//! # Determinism and the fixed draw order (normative)
//!
//! The engine uses a **single seedable PRNG per run**: given the same diagram
//! and seed, a run is exactly reproducible, and all carried state resets at the
//! start of each run/iteration. The concrete generator is constructed and
//! seeded by the engine once per run and passed into evaluation by mutable
//! reference; seeding is therefore the implementor's responsibility.
//!
//! The Milestone 1 contract pins SplitMix64 as the run PRNG and dice use
//! modulo-rejection rolls layered on [`Rng::next_u64`]. Within a step, random
//! flow-rate labels draw in ascending origin `node.id`, then ascending
//! `connection.id`; that cross-connection order is owned by the engine. A
//! single label evaluation consumes its draws left-to-right (`2D6` draws
//! twice). Fixed integer labels and `all` labels draw nothing.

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
