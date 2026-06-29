//! # sim-engine
//!
//! The deterministic headless simulation core for the node-based resource-economy
//! platform. Milestone 1 now covers the shared sim-spec fixture surface: a
//! discrete time loop running a synchronous snapshot/stage/commit step
//! model over `source`, `pool`, `drain`, `converter`, `delay`, `register`, and
//! `endCondition` nodes with resource connections, activators, dice/fixed/`all`
//! flow-rate labels, register formulas, and state modifiers.
//!
//! The M1 step pipeline is: snapshot → register evaluation → eligibility →
//! flow resolve + stage → commit → post-commit modifiers → record/end-condition
//! check → step-limit check. Node modifiers apply directly to committed pool
//! state before recording; label modifiers update fixed integer resource rates
//! used by the next step.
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
pub mod formula;
pub mod model;
pub mod modifier;
pub mod nodes;
pub mod result;
pub mod rng;
pub mod trigger;
pub mod validate;

// Curated public surface (see the module-layout note above). Each bead that
// introduces a public name re-exports it here.
pub use engine::{run, run_multiple, MultiRunParams, RunParams}; // sim-engine-xmm.7
pub use error::EngineError; // sim-engine-xmm.2
pub use model::{load, load_value, Diagram}; // sim-engine-xmm.2
pub use result::{BatchResult, RunResult, StepStats}; // sim-engine-xmm.3
