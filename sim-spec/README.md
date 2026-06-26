# sim-spec

The language-neutral contract for a node-based resource-economy simulation
platform. Milestone 1 delivers exactly three things: (1) a **minimal diagram
JSON Schema** (draft 2020-12) covering a `pool` node, a `source` node, and a
`resource` connection whose flow-rate label is an integer-syntax string
(pattern `^(0|[1-9][0-9]*)$`, deliberately a JSON string — not a number — to
reserve room for richer expressions later); (2) the **"tap & bucket"
golden fixture** — a single `source → pool` diagram plus its expected per-step
resource series — along with the fixture file format; and (3) a thin **Rust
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
cargo run -p sim-conform # run the conformance runner (placeholder in M1)
```

The runner's `validate` and `conform` subcommands, the schema, and the fixtures
are added incrementally by the Milestone 1 task graph (tracked in beads).

## License

MIT — see [LICENSE](LICENSE).
