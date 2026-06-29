//! # sim-engine
//!
//! The deterministic headless simulation core for the node-based resource-economy
//! platform. Milestone 1 makes the *tap and bucket* fixture pass: a discrete
//! time loop running a synchronous two-phase (snapshot → commit) step model over
//! a tiny node set (a `pool` and an automatic `source`) connected by integer-rate
//! `resource` connections whose flow-rate labels are resolved by calling the
//! [`sim_expression`] crate.
//!
//! The M1 step pipeline is: snapshot → eligibility → flow resolve + stage →
//! commit → record → step-limit check. (The register/trigger/modifier phases are
//! out of M1 scope.)
//!
//! This file declares every module up front so module *bodies* are filled in by
//! their own milestone beads with minimal contention. `lib.rs` is the one
//! intentional coordination point for the crate's public surface: following the
//! sibling `sim-expression` convention, beads that introduce a public type
//! curate it here via a `pub use` re-export (the engine bead, for example, adds
//! the `run` re-export). The `sim-engine-adapter` binary is a separate crate and
//! sees only what this crate re-exports as `pub`.

pub mod condition;
pub mod engine;
pub mod env;
pub mod error;
pub mod flow;
pub mod model;
pub mod modifier;
pub mod nodes;
pub mod result;
pub mod rng;
pub mod validate;

// Curated public surface (see the module-layout note above). Each bead that
// introduces a public name re-exports it here.
pub use engine::{run, run_multiple, MultiRunParams, RunParams}; // sim-engine-xmm.7
pub use error::EngineError; // sim-engine-xmm.2
pub use model::{load, load_value, Diagram}; // sim-engine-xmm.2
pub use result::{BatchResult, RunResult, StepStats}; // sim-engine-xmm.3
