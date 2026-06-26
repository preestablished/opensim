//! `conform` subcommand: run fixtures through an engine adapter and diff the
//! actual per-step series against each fixture's `expect.series`.
//!
//! Stub for Milestone 1 scaffold. The real implementation (drive the adapter
//! over the JSON boundary in `adapter`, or the built-in `adapter_reference`,
//! then perform the exact key-set-strict diff and exit non-zero on mismatch)
//! lands in sim-spec-kkq.

use std::process::ExitCode;

/// Run each fixture in `fixtures` through `engine` and diff. Stub: succeeds
/// without running anything.
pub fn run(fixtures: &[std::path::PathBuf], engine: &str) -> ExitCode {
    // TODO(sim-spec-kkq): drive the adapter and perform the key-set-strict diff.
    eprintln!(
        "conform: not yet implemented (stub) — would run {} fixture(s) against engine '{}'",
        fixtures.len(),
        engine
    );
    ExitCode::SUCCESS
}
