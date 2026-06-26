# sim-engine

The deterministic headless simulation core for the node-based resource-economy platform. Milestone 1 has exactly one job: make the *tap and bucket* fixture pass — a discrete time loop running a synchronous two-phase (snapshot → commit) step model over a `pool` fed by an automatic `source` through an integer-rate `resource` connection, with flow-rate labels resolved by calling the sibling [`sim-expression`](../sim-expression) crate. The crate ships as a Rust library (`sim_engine`) plus a `sim-engine-adapter` binary that speaks sim-spec's JSON-in/JSON-out conformance contract (see [`../sim-spec/docs/contract-m1.md`](../sim-spec/docs/contract-m1.md)).

The engine and the `sim-engine-adapter` binary are implemented and pass the
sim-spec tap & bucket conformance fixture. See [`CONTRIBUTING.md`](CONTRIBUTING.md)
for the M1 architecture and growth discipline.

## Build, test, run

```sh
cargo build            # compiles the library and the sim-engine-adapter binary
cargo test             # runs the test suite (engine + adapter subprocess)
# Run the conformance adapter: stdin is { "diagram": ..., "run": ... };
# stdout is { "series": { "<nodeId>": [..] } }.
cargo run --bin sim-engine-adapter < input.json
```

## License

MIT — see [`LICENSE`](LICENSE).
