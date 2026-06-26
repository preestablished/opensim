//! `sim-engine-adapter` — the conformance adapter binary.
//!
//! It will implement sim-spec's JSON-in/JSON-out contract: read a model +
//! run request on stdin, drive [`sim_engine`], and write the run result to
//! stdout. The real implementation lands in the conformance-adapter bead; this
//! stub only establishes the binary target (referenced verbatim as
//! `sim-engine-adapter` by the adapter-tests bead and the CI `--engine` path).

fn main() {
    // TODO(conformance-adapter bead): parse stdin JSON, run the engine, emit
    // the result JSON on stdout.
    eprintln!("sim-engine-adapter: not yet implemented");
    std::process::exit(1);
}
