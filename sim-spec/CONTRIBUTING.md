# Contributing to sim-spec

`sim-spec` is the **language-neutral contract** for a node-based resource-economy
simulation platform. It is deliberately small: **schema + data + a thin runner**,
and nothing more. Everything else in the platform (the engine, the editor,
exporters) is tested *against* this repo, so its surface must stay minimal,
precise, and always green.

## What lives here

| Piece | What it is |
|-------|------------|
| `schema/diagram.schema.json` | The diagram contract, as data (JSON Schema draft 2020-12). |
| `fixtures/` | Golden fixtures: a diagram + run parameters + the expected per-step series. |
| `docs/contract-m1.md` | The **normative** contract: step convention, step semantic, field table, and the engine-adapter JSON boundary. The schema, fixtures, and reference adapter are authored *against* this. |
| `docs/fixture-format.md` | The fixture file format and its self-consistency rules. |
| `crates/sim-conform` | The thin conformance runner CLI (`validate` + `conform`) and the built-in reference adapter. |
| `schema/tests/`, `crates/sim-conform/tests/` | Schema sample data and the runner tests. |

There is **no** engine here, no service, no network, no database — just the
contract and a runner that checks things against it.

## `validate` vs `conform` — the two modes

The runner has two distinct jobs; keep them distinct.

- **`validate <fixture-or-diagram>`** proves a fixture (or bare diagram) is
  **well-formed and internally consistent**. It runs the JSON Schema, the
  referential endpoint checks (resource connections are source-to-pool or
  pool-to-drain, with `"all"` valid only for pool-to-drain pulls), and the
  fixture self-consistency rules from
  `docs/fixture-format.md`. It performs **no** simulation and does **not** look at
  whether `expect` is *behaviorally* correct. This is the "no engine wired" mode.

- **`conform <fixtures...> --engine <adapter>`** proves an **engine reproduces
  the expected behavior**. It hands the adapter the fixture's `diagram` + `run`
  (never `expect`), captures the adapter's per-step series, and diffs it against
  `expect.series` — **exactly** (no tolerance) and **key-set-strict**. The
  built-in reference adapter computes the series independently from the diagram,
  so a green `conform` is a real check, not a tautology.

A fixture is therefore simultaneously a `validate` target (is it well-formed?)
and a `conform` oracle (does the engine match it?).

## Growth discipline (the most important rule)

**The schema and fixtures grow ONE node type at a time, in lockstep with the
engine that implements it.** Concretely:

1. Do not pre-author schema, fixtures, or reference-adapter behavior for a node
   type, label form, or feature that no fixture yet needs. (M1 is exactly:
   `pool`, `source`, and `drain` nodes; source-to-pool and pool-to-drain
   `resource` connections; integer-string flow-rate labels; and `"all"` only for
   pool-to-drain pulls — see the scope guard in `docs/contract-m1.md`.)
2. When a new node type is added, it arrives as a coherent set: the contract note
   update, the schema extension, at least one fixture exercising it, and the
   reference adapter implementing its step semantic — together, in step with the
   engine milestone that consumes it.
3. Because each addition ships with a passing fixture, **the conformance suite is
   always green and always meaningful**: every node type in the schema is one the
   reference adapter can simulate and at least one fixture pins.

This is what keeps `sim-spec` a trustworthy foundation: if it is green, every
contract it expresses is real and reproducible.

## Changing the contract

Anything pinned in `docs/contract-m1.md` (field names, the step semantic, the
adapter JSON boundary, the string flow-rate label) is a **frozen contract** that
downstream repos depend on. Changing it — or changing the schema, a golden
fixture's expected series, or the fixture format — is a deliberate,
breaking-by-default event:

1. Update the contract note / schema / fixtures together so they stay consistent.
2. Add an entry to the **schema/behavior changelog** describing the semantic
   change and its impact on consumers.
3. Keep the conformance suite green: a contract change that makes a fixture red is
   a real break, not a CI annoyance — reconcile it deliberately.

## Before you push

`sim-spec` is a subdirectory of the `opensim` monorepo, so the CI gate lives at
the **repository root**: `.github/workflows/ci.yml` (i.e. `../.github/...`
relative to this directory). It runs the same checks you can run locally from
`sim-spec/`:

```bash
cd sim-spec
cargo build
cargo test
cargo fmt --check
cargo clippy --all-targets -- -D warnings
for f in fixtures/*.json; do cargo run -- validate "$f"; done
cargo run -- conform fixtures/*.json --engine reference
```

A red `cargo test` or a red `conform` run blocks merge.
