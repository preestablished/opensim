# sim-engine

The deterministic headless simulation core for the node-based resource-economy platform. Milestone 1 has exactly one job: make the *tap and bucket* fixture pass — a discrete time loop running a synchronous two-phase (snapshot → commit) step model over a `pool` fed by an automatic `source` through an integer-rate `resource` connection, with flow-rate labels resolved by calling the sibling [`sim-expression`](../sim-expression) crate. The crate ships as a Rust library (`sim_engine`) plus a `sim-engine-adapter` binary that speaks sim-spec's JSON-in/JSON-out conformance contract.

## Build, test, run

```sh
cargo build            # compiles the library and the sim-engine-adapter binary
cargo test             # runs the test suite
cargo run --bin sim-engine-adapter < input.json   # run the conformance adapter
```
