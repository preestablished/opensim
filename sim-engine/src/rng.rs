//! The run's deterministic, seeded pseudo-random number generator.
//!
//! [`SeededRng`] implements the frozen [`sim_expression::Rng`] trait
//! (`next_u64`). M1's only label form is a fixed integer literal, which draws no
//! randomness, so this generator is never consumed at runtime in M1 — it is
//! scaffolded now so randomness-bearing label forms in later milestones slot in
//! without an API change, and so the "single seedable PRNG per run, reset at the
//! start of each run" determinism rule has a concrete home.
//!
//! Seeding is the implementor's responsibility (the trait pins neither an
//! algorithm nor a seed width). The generator is **SplitMix64**: a small,
//! well-known `u64`-state PRNG with no external dependencies. The constructor
//! takes a plain `seed: u64` (not the engine's run-params type) so this module
//! stays independent of the engine bead, and [`SeededRng::reset`] restores the
//! initial stream so each run/iteration replays identically from the same seed.

use sim_expression::Rng;

/// SplitMix64's odd increment (the golden-ratio constant) and its two mixing
/// multipliers. These are the published SplitMix64 constants.
const GAMMA: u64 = 0x9E37_79B9_7F4A_7C15;
const MIX_1: u64 = 0xBF58_476D_1CE4_E5B9;
const MIX_2: u64 = 0x94D0_49BB_1331_11EB;

/// A deterministic, seedable PRNG (SplitMix64) for one run.
///
/// Constructed from a plain seed; the same seed always produces the same
/// `next_u64` stream, and [`reset`](SeededRng::reset) returns the generator to
/// the start of that stream. Intentionally not `Copy`: it is mutable stream
/// state, and a silent copy would fork the stream by accident.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SeededRng {
    /// The seed the generator was created with; retained so [`reset`] can
    /// restore the initial stream.
    ///
    /// [`reset`]: SeededRng::reset
    seed: u64,
    /// The current internal state, advanced by each draw.
    state: u64,
}

impl SeededRng {
    /// Create a generator seeded with `seed`. The first [`next_u64`] draw and
    /// every subsequent draw are fully determined by this seed.
    ///
    /// [`next_u64`]: SeededRng::next_u64
    pub fn new(seed: u64) -> Self {
        SeededRng { seed, state: seed }
    }

    /// Reset the stream to its initial state, so the next draw repeats the very
    /// first value produced after construction. Used to replay a run from its
    /// seed (later milestones reset per run/iteration).
    pub fn reset(&mut self) {
        self.state = self.seed;
    }
}

impl Rng for SeededRng {
    fn next_u64(&mut self) -> u64 {
        // SplitMix64: advance the state by the fixed increment, then mix.
        self.state = self.state.wrapping_add(GAMMA);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(MIX_1);
        z = (z ^ (z >> 27)).wrapping_mul(MIX_2);
        z ^ (z >> 31)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draws(rng: &mut SeededRng, n: usize) -> Vec<u64> {
        (0..n).map(|_| rng.next_u64()).collect()
    }

    #[test]
    fn same_seed_yields_identical_sequence() {
        let mut a = SeededRng::new(42);
        let mut b = SeededRng::new(42);
        assert_eq!(draws(&mut a, 16), draws(&mut b, 16));
    }

    #[test]
    fn different_seeds_diverge() {
        let mut a = SeededRng::new(1);
        let mut b = SeededRng::new(2);
        assert_ne!(draws(&mut a, 8), draws(&mut b, 8));
    }

    #[test]
    fn reset_restores_the_initial_stream() {
        let mut rng = SeededRng::new(0xDEAD_BEEF);
        let first = draws(&mut rng, 10);
        rng.reset();
        let replay = draws(&mut rng, 10);
        assert_eq!(first, replay);
    }

    #[test]
    fn seed_zero_still_produces_a_varied_stream() {
        // SplitMix64 does not get stuck at 0 (unlike a bare xorshift): a 0 seed
        // must still advance.
        let mut rng = SeededRng::new(0);
        let xs = draws(&mut rng, 4);
        assert_ne!(xs[0], 0);
        assert!(xs.windows(2).any(|w| w[0] != w[1]));
    }

    #[test]
    fn matches_canonical_splitmix64_vector() {
        // Known-answer vector: SplitMix64 seeded with 0 produces this exact
        // stream. Pinning it guards against an algorithm regression and protects
        // the cross-engine determinism property (the stream must be reproducible
        // by any conforming engine, not merely stable within this one).
        let mut rng = SeededRng::new(0);
        assert_eq!(
            draws(&mut rng, 4),
            vec![
                0xe220_a839_7b1d_cdaf,
                0x6e78_9e6a_a1b9_65f4,
                0x06c4_5d18_8009_454f,
                0xf88b_b8a8_724c_81ec,
            ]
        );
    }

    #[test]
    fn usable_through_the_rng_trait_object() {
        // Confirms dyn-compatibility and that the impl is wired to the trait.
        let mut rng = SeededRng::new(7);
        let via_inherent = {
            let mut r = SeededRng::new(7);
            r.next_u64()
        };
        let dynr: &mut dyn Rng = &mut rng;
        assert_eq!(dynr.next_u64(), via_inherent);
    }
}
