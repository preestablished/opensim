//! Passive-register formula resolution.
//!
//! Register formulas are parsed and evaluated by `sim-expression`; the engine
//! only maps the error context and coerces the numeric result into the integer
//! slot exposed by a register.

use sim_expression::{evaluate_formula, Environment};

use crate::error::EngineError;

/// Resolve a passive-register formula and truncate the numeric result toward
/// zero for the register's integer value.
pub fn resolve_formula(formula: &str, env: &impl Environment) -> Result<u64, EngineError> {
    let value = evaluate_formula(formula, env).map_err(EngineError::Formula)?;
    Ok(value.trunc() as u64)
}
