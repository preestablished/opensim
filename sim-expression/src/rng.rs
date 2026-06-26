//! The injected, seedable `Rng` interface used by future randomness-bearing
//! grammar forms (dice, etc.).
//!
//! Part of the frozen public API. Unused at runtime by M1's integer-literal
//! form. Future forms must honor the fixed seeded-PRNG draw-order rule from the
//! simulation-engine spec. Implemented by `sim-expression-5qm`.
