//! sim-conform — conformance runner for the sim-spec diagram contract.
//!
//! Two subcommands form the contract surface (see `docs/contract-m1.md` and
//! `docs/fixture-format.md`):
//!
//! * `validate <fixture-or-diagram>...` — schema validation + fixture
//!   self-consistency checks. No simulation; non-zero exit on violation.
//! * `conform <fixtures...> --engine <adapter>` — run each fixture through an
//!   engine adapter and diff the actual series or batch against `expect`
//!   (exact, key-set-strict); non-zero exit on mismatch.
//!
//! Milestone 1 scaffold: argument parsing and the module layout are in place;
//! both subcommands are no-op stubs that succeed. Downstream tasks fill in the
//! modules declared below — they MUST use these exact module/file names.

mod adapter;
mod adapter_reference;
mod conform;
mod fixture;
mod schema;
mod validate;

use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand};

// `about` (no value) sources the help summary from the crate `description`.
#[derive(Debug, Parser)]
#[command(name = "sim-conform", version, about, long_about = None)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Validate a fixture (or bare diagram) against the schema and the fixture
    /// self-consistency rules. Exits non-zero on any violation.
    Validate {
        /// Paths to fixture or diagram JSON files (at least one).
        #[arg(required = true, value_name = "PATH")]
        paths: Vec<PathBuf>,
    },
    /// Run one or more fixtures through an engine adapter and diff the actual
    /// per-step series or batch against each fixture's `expect`. Exits non-zero
    /// on any conformance mismatch.
    Conform {
        /// Paths to fixture JSON files (at least one).
        #[arg(required = true, value_name = "FIXTURE")]
        fixtures: Vec<PathBuf>,
        /// Engine adapter to drive: a subprocess command line, or the literal
        /// `reference` for the built-in reference adapter (the default).
        #[arg(long, value_name = "ADAPTER", default_value = "reference")]
        engine: String,
    },
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match cli.command {
        Command::Validate { paths } => validate::run(&paths),
        Command::Conform { fixtures, engine } => conform::run(&fixtures, &engine),
    }
}
