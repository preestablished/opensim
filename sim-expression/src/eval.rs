//! The evaluator and the public `evaluate_flow_rate` entry point.
//!
//! Walks the AST to a deterministic `i64` flow rate, applying the absent/empty
//! label default of `1`. Holds the frozen public API function the simulation
//! engine calls. Implemented by the evaluator + public API task.
