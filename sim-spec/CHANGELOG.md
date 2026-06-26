# sim-spec Schema & Behavior Changelog

This changelog tracks changes to the **contract** `sim-spec` owns: the diagram
JSON Schema, the fixture format, the normative step semantic, and the
engine-adapter JSON boundary. It records *semantic* changes that affect what a
conforming engine must produce — not routine code refactors.

`sim-spec` is the foundation every downstream repo is tested against, so a change
here can be a **breaking change** for consumers. The format loosely follows
[Keep a Changelog](https://keepachangelog.com/); entries are grouped by the
contract surface they touch.

## Update discipline

Any change to the schema, a golden fixture's expected series, the fixture format,
the step semantic, or the adapter JSON boundary is a **deliberate, breaking-by-
default event** and MUST:

1. Update the affected artifacts **together** so the contract stays
   self-consistent (e.g. a schema change lands with the fixture and reference
   adapter that exercise it — the growth discipline in
   [`CONTRIBUTING.md`](CONTRIBUTING.md)).
2. Keep the conformance suite green: a contract change that turns a fixture red is
   a real break to reconcile, not CI noise.
3. Add an entry here describing the change and its impact on consumers (schema
   field added/changed, new node type, changed series semantics, …).

The schema carries a top-level integer `version`; bump it when a change is not
backward-compatible for existing diagrams, and note the bump in the entry.

---

## [Milestone 1] — 2026-06-26

The initial language-neutral contract: the minimal slice needed for a
`source → pool` economy.

### Schema (`schema/diagram.schema.json`, `version: 1`)

- **Nodes:** `pool` and `source` only, discriminated by `type`. Common fields
  `id`, `type`, optional `label`, `showInChart` (boolean, permitted `true` only
  on a `pool`). A `source` carries `activationMode` (const `"automatic"` in M1);
  a `pool` carries `resources` (a closed object keyed by the single implicit
  color id `"default"`, non-negative integer counts) and omits `activationMode`.
- **Connections:** a single `resource` kind with `id`, `kind` (const
  `"resource"`), `originId`, `targetId`, and a flow-rate `label`. The `label` is
  a **JSON string** constrained to non-negative-integer syntax
  (`^(0|[1-9][0-9]*)$`) — deliberately a string, not a number, to reserve the
  seam where a future `sim-expression` grammar widens it. Moving string→number
  later is a breaking change, so it is pinned now.
- **Integer-only:** resource counts and flow rates are non-negative integers;
  fractional values are rejected. `additionalProperties: false` at every level.
- Referential endpoint constraints (`originId` → a source, `targetId` → a pool)
  and the cross-reference checks are enforced by the runner's `validate`, not by
  the JSON Schema (which cannot resolve references by value).

### Behavior — normative M1 step semantic (`docs/contract-m1.md`)

- **Step-index convention:** step 0 is the initial state (no firing); step 1 is
  the first executed step. A run of `N` steps records `N + 1` values per series
  (indices `0..N`).
- **Step semantic:** at each executed step, every automatic source pushes its
  outgoing connection's integer rate into the target pool (push-out only,
  unlimited supply); a pool's value is its previous value plus net inbound, with
  no capacity limit. A pool's value is the sum of its `resources` counts.
- **Determinism:** `run.seed` is recorded but does not affect M1 output (no
  randomness); the conformance diff is exact and key-set-strict.

### Fixtures & format (`docs/fixture-format.md`, `fixtures/`)

- The fixture format: `{ name, description, diagram, run: { mode, seed, steps },
  expect: { series: { <nodeId>: number[] } } }`, with closed objects and the
  self-consistency rules (`expect.series` keyed by exactly the `showInChart`
  nodes; length `N + 1`; baseline equals the node's initial count; non-negative
  integer values; `mode == "quick"`).
- **`fixtures/tap-and-bucket.json`** — the golden reference: a `source` (rate
  `1`, automatic) filling a `pool` from `0` over `5` steps, pool series
  **`[0, 1, 2, 3, 4, 5]`**. This exact array is normative.

### Runner (`crates/sim-conform`)

- `validate` (schema + referential + fixture self-consistency, no simulation) and
  `conform` (drive an engine adapter, exact key-set-strict diff against
  `expect.series`).
- The **engine-adapter JSON boundary** is frozen: input `{ diagram, run }` (never
  `expect`); output `{ series: { <nodeId>: number[] } }` keyed by the
  `showInChart` nodes, `N + 1` entries each. A built-in reference adapter computes
  the series independently from the diagram.
