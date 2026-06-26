//! `validate` subcommand: schema validation + fixture self-consistency checks.
//!
//! Stub for Milestone 1 scaffold. The real implementation (schema-validate the
//! diagram, then enforce the fixture self-consistency rules from
//! `docs/fixture-format.md`, exiting non-zero on any violation) lands in
//! sim-spec-25n, building on the `schema` and `fixture` modules.

use std::path::Path;
use std::process::ExitCode;

/// Validate the fixture/diagram at `path`. Stub: succeeds without checking.
pub fn run(path: &Path) -> ExitCode {
    // TODO(sim-spec-25n): schema-validate the diagram and enforce the fixture
    // self-consistency rules; exit non-zero on any violation.
    eprintln!(
        "validate: not yet implemented (stub) — would validate {}",
        path.display()
    );
    ExitCode::SUCCESS
}
