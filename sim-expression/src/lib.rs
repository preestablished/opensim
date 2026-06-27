//! # sim-expression
//!
//! The label and expression engine for the node-based resource-economy
//! simulation platform. It turns a connection's *label* (a small string such
//! as `"2"`, `"13"`, or absent) into a deterministic flow rate that the
//! simulation engine consumes.
//!
//! ## Architecture
//!
//! Evaluation is a three-stage pipeline, built so new grammar forms are added
//! *additively* — a new token kind, a new AST node, and a new evaluator arm —
//! without changing the public API shape:
//!
//! ```text
//! label string  ──tokenizer──▶  tokens  ──parser──▶  AST  ──evaluator──▶  flow rate
//! ```
//!
//! - [`token`] — pure tokenizer over the label string.
//! - [`ast`]   — the abstract syntax tree (one node kind in M1).
//! - [`eval`]  — the evaluator and the public [`evaluate_flow_rate`] entry point.
//! - [`error`] — the typed [`LabelError`] returned on any malformed input.
//! - [`env`](mod@env)   — the injected [`Environment`] (node values, diagram default die).
//! - [`rng`]   — the injected, seedable [`Rng`] used by future randomness-bearing forms.
//!
//! ## Public API contract (frozen)
//!
//! The simulation engine (`sim-engine`, milestone #3) links this crate directly
//! and depends on these names. They are **frozen** — internal details may be
//! refined, but renaming any of them is a breaking change that requires
//! updating the `sim-engine` M1 prompt, which is written against these exact
//! names:
//!
//! ```ignore
//! fn evaluate_flow_rate(label: &str, env: &impl Environment, rng: &mut impl Rng)
//!     -> Result<FlowRate, LabelError>;
//! ```
//!
//! plus the [`FlowRate`] return type, [`Environment`] and [`Rng`] traits, and
//! the [`LabelError`] error type.
//!
//! ## Milestone 1 scope
//!
//! M1 implements exactly **one** label form: a fixed non-negative integer flow
//! rate (`0`, `2`, `13`). An absent, empty, or whitespace-only label evaluates
//! to the default rate `1`. Every other grammar form (dice, intervals,
//! multipliers, percentages, conditions, ranges, modifiers, triggers, the
//! function library, register formulas) and any WASM build are deferred to
//! later milestones and are added one form at a time — the deferred forms are
//! enumerated above, and each module's docs describe how it grows.
//!
//! Evaluation is pure and deterministic. M1's single form uses neither the
//! [`Environment`] nor the [`Rng`], so its results are seed-independent; both
//! interfaces still exist now so later forms slot in without an API change.

// --- Module declarations -------------------------------------------------
//
// Each module is implemented by its own milestone-1 task and starts as a
// minimal stub. The pipeline modules:
pub mod ast;
pub mod eval;
pub mod token;

// The error model:
pub mod error;

// The injected interfaces (part of the public surface, unused at runtime in M1):
pub mod env;
pub mod rng;

// --- Public API re-exports (frozen names for sim-engine) -----------------
//
// Each re-export lands as its owning module implements the type/function. When
// a symbol enters scope here, its references in the crate docs above are
// promoted from plain `code` spans back to intra-doc links.
pub use env::Environment; // sim-expression-5qm
pub use error::LabelError; // sim-expression-5b9
pub use eval::{evaluate_flow_rate, FlowRate}; // sim-expression-d13 / sim-expression-hxq.3
pub use rng::Rng; // sim-expression-5qm
