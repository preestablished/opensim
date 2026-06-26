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
//! This file declares every module up front so each later milestone bead edits
//! only its own file and never contends on `lib.rs`.

pub mod engine;
pub mod env;
pub mod error;
pub mod flow;
pub mod model;
pub mod nodes;
pub mod result;
pub mod rng;
pub mod validate;
