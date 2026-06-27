# sim-spec

The language-neutral contract for a node-based resource-economy simulation
platform. Milestone 1 delivers exactly three things: (1) a **minimal diagram
JSON Schema** (draft 2020-12) covering `pool`, `source`, and `drain` nodes plus
`resource` connections for `source → pool` and `pool → drain` flow. Flow-rate
labels are JSON strings: integer-syntax strings (pattern
`^(0|[1-9][0-9]*)$`) everywhere, plus the literal `"all"` for pool-to-drain
pulls; (2) golden fixtures for **"tap & bucket"** and bathtub drain behavior
with expected per-step resource series; and (3) a thin **Rust
conformance runner** (`sim-conform`) that validates fixtures against the schema
and, via a pluggable engine-adapter interface (with a built-in reference
adapter), checks an engine's per-step output against the expected series. This
is the foundation repo everything else is tested against; the surface stays
minimal and grows one node type at a time.

## Build & run

This is a Cargo workspace pinned to the `stable` toolchain via
`rust-toolchain.toml`. The conformance runner lives in `crates/sim-conform`.

```bash
cargo build              # build the workspace
cargo run -p sim-conform -- validate fixtures/tap-and-bucket.json
cargo run -p sim-conform -- conform fixtures/tap-and-bucket.json --engine reference
```

The runner's `validate` and `conform` subcommands also cover the committed
bathtub fixtures under `fixtures/`.

## License

MIT — see [LICENSE](LICENSE).
