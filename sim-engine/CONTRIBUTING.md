# Contributing to sim-engine

This crate is the deterministic headless simulation core for the node-based
resource-economy platform. Like its siblings it is built to **grow one piece at
a time** while keeping a small, stable surface and staying conformant to the
shared `sim-spec` contract. Read this before adding a node type, a label form,
or a run feature.

## Growth discipline

1. **Node types grow one at a time, in lockstep with `sim-spec`.** Add a node
   type only when a milestone needs it *and* the `sim-spec` schema can express
   it. Milestone 1 now ships automatic `source`, `drain`, and `converter`
   nodes, `pool` nodes, `endCondition` nodes, resource connections, and state
   connections for activators and modifiers. Do not
   pre-build node types, connection kinds, capacity logic, colors, or fields that
   the vendored schema (`schema/diagram.schema.json`) does not yet define; the
   schema rejects them and the conformance gate would have nothing to check them
   against.

2. **Label forms grow in lockstep with `sim-expression`.** Flow-rate,
   condition, and modifier expression semantics are resolved by *calling*
   `sim-expression` (see `src/flow.rs`, `src/condition.rs`, and
   `src/modifier.rs`). This crate may still perform endpoint-specific syntactic
   checks around those labels. M1 exercises fixed non-negative-integer, `"all"`,
   dice, condition, and signed modifier labels. Label modifiers are
   intentionally narrower than node modifiers: they may target only
   fixed-integer resource labels and must themselves be integer modifiers. A new
   label form is added to `sim-expression` first (one form at a time, per that
   crate's `CONTRIBUTING.md`) and consumed here without changing the call site.
   Do not build label handling the evaluator does not yet support.

3. **No speculative scaffolding.** Until a feature is implemented, it is absent,
   not half-wired. Module stubs exist so each milestone bead edits its own file,
   but a stub stays empty until its bead lands.

4. **Determinism is a hard contract.** A run is fully reproducible from its
   seed. Dice labels draw only from the injected `Rng` and honor
   `sim-expression`'s fixed seeded-PRNG draw order, so the stream is identical
   across conforming engines. Modifier application does not consume PRNG draws.
   All M1 state math is integer.

5. **Conformance is the merge gate.** Every change must keep the `sim-spec`
   conformance suite green (see *Quality gates*). CI runs the shared fixture set
   listed below, including modifier fixtures; a red `conform` run blocks merge.

## Pinned `sim-expression` dependency and its frozen API

M1 depends on **`sim-expression` v0.1.0** (a path dependency pinned to that
version in `Cargo.toml`). It consumes exactly this **frozen public API**, and
renaming or reshaping any of these is a *coordinated breaking change* across
both crates (and the milestone prompts):

- `evaluate_flow_rate(label, &impl Environment, &mut impl Rng) -> Result<FlowRate, LabelError>`
  — the single entry point for resolving a connection's flow-rate label.
- `FlowRate` (`Fixed(n)` or `All`, `#[non_exhaustive]`) — consumed by the engine
  at the endpoint-specific staging site.
- the `Environment` trait (`node_value`, `default_die`) — implemented here by
  `env::SnapshotEnv`.
- the `Rng` trait (`next_u64`) — implemented here by `rng::SeededRng`.
- `LabelError` (`#[non_exhaustive]`) — wrapped by `EngineError::Flow` via a
  `From` impl; we never match its variants (only its `Display`), so its additive
  growth does not break this crate.

## M1 architecture

```text
stdin {diagram, run}                                         stdout {series}
        │                                                          ▲
        ▼                                                          │
  sim-engine-adapter (src/bin/adapter.rs, thin JSON-in/JSON-out)   │
        │  load_value(diagram)            run(&diagram, params) ───┘
        ▼                                          ▲
  model + validate ──▶ Diagram            engine synchronous step loop
  (schema + serde +                       (snapshot → stage → commit → modifier → record)
   unique-id + endpoints)                        │ calls
                                          flow (sim-expression) · nodes · rng/env
                                                 │
                                          result: RunResult { series[nodeId][step] }
```

- **Library engine.** A discrete time loop running the M1 synchronous
  step model (`src/engine.rs`). **Step 0** records each charted node's baseline
  with no firing; **each executed step `t` in `1..=N`** snapshots current values
  (reads), stages resource movements and converter production (writes are
  staged, never observed mid-step), commits resource deltas, applies
  post-commit state modifiers, then records and checks end conditions. Node
  modifiers apply before recording and bypass capacity while still clamping at
  zero; label modifiers update fixed integer resource rates for the next step.
  A recorded series has exactly **`N + 1`** entries (the step-index convention,
  `sim-spec/docs/contract-m1.md` §1). State is per-node (`src/nodes.rs`), kept
  separate from the loop.
- **Result shape.** `RunResult` serializes to `{"series": {"<nodeId>": [..]}}`,
  keyed by exactly the `showInChart` nodes (`src/result.rs`).
- **Thin adapter.** `sim-engine-adapter` reads the `{diagram, run}` envelope on
  stdin, calls `load_value` + `run`, and writes the series JSON to stdout (exit
  0), or a diagnostic to stderr with empty stdout (non-zero) on any error. All
  logic lives in the library.
- **Conformance.** `sim-spec`'s `sim-conform` drives the adapter over the frozen
  subprocess JSON boundary (`contract-m1.md` §4); CI runs it as the merge gate.

The contract is the single source of truth: when this crate and
`sim-spec/docs/contract-m1.md` disagree, the contract wins and the engine is the
bug (unless the contract is itself changed via a deliberate edit).

## Forward-looking: native + WASM (no work now)

A later milestone is intended to add a WASM build. When it lands, the native and
WASM targets must build from **one codebase** and produce **bit-identical**
results for the same input (the conformance suite must pass identically on
both). M1 makes no `crate-type`/target changes toward this — it is noted here
only so future work preserves the single-codebase, bit-match invariant.

## Quality gates

Every change must keep these green; CI (`sim-engine-ci.yml`, under the
monorepo-root `.github/workflows/`) enforces them on push and PR, then runs the
conformance gate:

```sh
cargo build --locked          # Cargo.lock is committed (this crate ships a binary)
cargo test --locked           # engine unit tests + adapter subprocess round-trips
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --no-deps --locked   # broken doc links fail

# Conformance gate (the merge-blocking check), from the repo root:
#   build sim-conform from the sim-spec workspace, then:
#   sim-conform conform sim-spec/fixtures/tap-and-bucket.json \
#     sim-spec/fixtures/bathtub-growth.json \
#     sim-spec/fixtures/bathtub-equilibrium.json \
#     sim-spec/fixtures/bathtub-saturation.json \
#     sim-spec/fixtures/bathtub-drain-all.json \
#     sim-spec/fixtures/engine-of-growth.json \
#     sim-spec/fixtures/node-modifier-fractional.json \
#     sim-spec/fixtures/node-modifier-integer.json \
#     --engine <abs path to sim-engine/target/debug/sim-engine-adapter>
```
