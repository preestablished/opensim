//! # sim-expression
//!
//! The label and expression engine for the node-based resource-economy
//! simulation platform. It turns connection *labels* (small strings such as
//! `"2"`, `"13"`, `">=4"`, `"+1/3"`, `"*"`, or `"a>3 and b==0"`) into
//! deterministic flow rates, activator condition results, parsed
//! state-connection modifiers, classified state-connection triggers, or numeric
//! boolean register-formula results that the simulation engine consumes.
//!
//! ## Architecture
//!
//! Evaluation is a three-stage pipeline, built so new grammar forms are added
//! *additively* — a new token kind, a new AST node, and a new evaluator arm —
//! while preserving the frozen public API contracts:
//!
//! ```text
//! label string  ──tokenizer──▶  tokens  ──parser──▶  AST  ──evaluator──▶  public result
//! ```
//!
//! - [`token`] — pure tokenizer over the label string.
//! - [`ast`]   — the abstract syntax tree.
//! - [`eval`]  — the evaluator and public entry points.
//! - [`error`] — the typed [`LabelError`] returned on any malformed input.
//! - [`env`](mod@env)   — the injected [`Environment`] (node values, diagram default die).
//! - [`rng`]   — the injected, seedable [`Rng`] used by randomness-bearing forms.
//!
//! ## Public API contract (frozen)
//!
//! The simulation engine (`sim-engine`, milestone #3) links this crate directly
//! and depends on these names. They are **frozen** — internal details may be
//! refined, but renaming any of them is a breaking change that requires
//! coordinating downstream engine updates:
//!
//! ```ignore
//! fn evaluate_flow_rate(label: &str, env: &impl Environment, rng: &mut impl Rng)
//!     -> Result<FlowRate, LabelError>;
//!
//! fn evaluate_condition(label: &str, value: i64) -> Result<bool, LabelError>;
//!
//! fn evaluate_modifier(label: &str) -> Result<Modifier, LabelError>;
//!
//! fn evaluate_trigger(label: &str) -> Result<TriggerKind, LabelError>;
//!
//! fn evaluate_formula(formula: &str, env: &impl Environment) -> Result<f64, LabelError>;
//! ```
//!
//! plus the [`FlowRate`], [`Modifier`], and [`TriggerKind`] return types,
//! [`Environment`] and [`Rng`] traits, and the [`LabelError`] error type.
//! Condition, modifier, and trigger evaluation are deterministic and do not take
//! an environment or RNG; the engine supplies the caller-chosen integer value as
//! `value` for conditions. Formula evaluation is deterministic, reads variable
//! values from the supplied environment, and draws no RNG.
//!
//! ## Current label scope
//!
//! The crate implements fixed non-negative integer flow rates (`0`, `2`, `13`),
//! dice flow rates (`D`, `D6`, `2D`, `2D6`), and the lowercase `all` flow-rate
//! form. An absent, empty, or whitespace-only label evaluates to the default
//! fixed rate `1`. `all` is lowercase-only; surrounding whitespace is accepted,
//! while casing variants (`All`, `ALL`) and mixed-token forms (`all 1`,
//! `1 all`, `all all`) are [`LabelError::Parse`] errors.
//!
//! The crate also implements activator condition labels via
//! [`evaluate_condition`]: `==N`, `!=N`, `>=N`, `<=N`, `>N`, `<N`, `=N`, and
//! a bare `N` interpreted as equality in condition context. A bare integer is
//! therefore valid in both contexts but has context-specific meaning:
//! [`FlowRate::Fixed(N)`](FlowRate::Fixed) for flow rates and `value == N` for
//! conditions.
//! Source and drain activators use this same condition entry point. `sim-engine`
//! supplies the controlling pool's start-of-step integer value and owns endpoint
//! behavior such as target inhibition and conjunction across multiple
//! activators; this crate only returns the boolean condition result.
//!
//! The crate also implements state-connection modifier labels via
//! [`evaluate_modifier`]: `+`, `-`, `+N`, `-N`, `+N/D`, and `-N/D`. Evaluation
//! returns a parsed [`Modifier`] with a signed numerator and positive
//! denominator; `sim-expression` does not apply modifier semantics to resource
//! values. Downstream `sim-engine` consumes the parsed numerator/denominator and
//! applies the domain meaning.
//!
//! The crate also implements state-connection trigger labels via
//! [`evaluate_trigger`]: `*` for a forward trigger and `!` for a reverse trigger.
//! Evaluation returns a [`TriggerKind`] classification only; `sim-expression`
//! does not decide whether a trigger fires. Downstream `sim-engine` consumes the
//! classification and owns trigger propagation semantics.
//!
//! The crate also implements passive-register formulas via [`evaluate_formula`]:
//! one or more `VAR OP INT` terms joined by standalone lowercase `and`, for
//! example `a>3 and b==0`. Variables are single lowercase ASCII letters bound by
//! the engine to input origins. Each variable value is read from
//! [`Environment::node_value`], truncated toward zero at the comparison point,
//! and compared to the integer threshold. The result is numeric boolean:
//! `1.0` for true and `0.0` for false.
//!
//! ```
//! use sim_expression::{
//!     evaluate_formula, evaluate_modifier, evaluate_trigger, Environment, Modifier, TriggerKind,
//! };
//!
//! struct Env;
//! impl Environment for Env {
//!     fn node_value(&self, id: &str) -> Option<f64> {
//!         match id {
//!             "a" => Some(4.0),
//!             "b" => Some(0.0),
//!             _ => None,
//!         }
//!     }
//!     fn default_die(&self) -> Option<u32> { None }
//! }
//!
//! assert_eq!(
//!     evaluate_modifier("+1/3"),
//!     Ok(Modifier { numerator: 1, denominator: 3 })
//! );
//! assert_eq!(evaluate_trigger("*"), Ok(TriggerKind::Forward));
//! assert_eq!(evaluate_formula("a>3 and b==0", &Env), Ok(1.0));
//! ```
//!
//! Every other grammar form (intervals, multipliers, percentages, ranges,
//! the function library) and any WASM build are deferred to later milestones and
//! are added one form at a time.
//!
//! Evaluation is deterministic given the injected [`Environment`] and [`Rng`]
//! stream. Fixed-integer and `all` forms use neither input and consume no RNG
//! draws. Dice forms draw from [`Rng`], and bare `D`/`yD` also reads
//! [`Environment::default_die`]. Conditions are pure functions of `(label,
//! value)`. Modifiers and triggers are pure parses of `label`. Formulas are
//! pure functions of `(formula, env)`.

// --- Module declarations -------------------------------------------------
//
// The pipeline modules:
pub mod ast;
pub mod eval;
pub mod token;

// The error model:
pub mod error;

// The injected interfaces (part of the public surface):
pub mod env;
pub mod rng;

// --- Public API re-exports (frozen names for sim-engine) -----------------
//
// Each re-export lands as its owning module implements the type/function. When
// a symbol enters scope here, its references in the crate docs above are
// promoted from plain `code` spans back to intra-doc links.
pub use env::Environment; // sim-expression-5qm
pub use error::LabelError; // sim-expression-5b9
pub use eval::{
    evaluate_condition, evaluate_flow_rate, evaluate_formula, evaluate_modifier, evaluate_trigger,
    FlowRate, Modifier, TriggerKind,
}; // sim-expression-d13 / sim-expression-hxq.3 / sim-expression-b8p.7 / sim-expression-6lh
pub use rng::Rng; // sim-expression-5qm
