//! The abstract syntax tree.
//!
//! For M1 it contains only the fixed non-negative integer literal node. Growth
//! is additive: later grammar forms add new node kinds without changing the
//! public API. Implemented by `sim-expression-nye`.
