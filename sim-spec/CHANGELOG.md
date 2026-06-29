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

## [Delay increment] — 2026-06-29

### Additive automatic delay node extension (`version: 1`)

- **Schema:** added `type: "delay"` nodes with required
  `activationMode: "automatic"`, optional `label`, no `resources`/`capacity`,
  and boolean `showInChart` for the delay's in-process count. Existing
  version-1 diagrams keep their meaning, so the schema still uses `version: 1`.
- **Connections/validation:** added `pool → delay` and `delay → pool` resource
  endpoint pairs. `validate` requires each delay to have exactly one inbound
  pool input and one outbound pool output, rejects `"all"` and dice labels on
  delay inputs and outputs, and rejects non-positive delay output steps.
- **Behavior:** delays carry a run-local per-cohort buffer initialized empty.
  Each step admits up to the fixed input rate from the origin pool snapshot,
  releases the cohort admitted exactly `d` steps earlier at commit, drops
  releases that exceed output-pool capacity, advances the delay clock once per
  committed step, and records charted delay values as in-process counts.
- **Fixtures:** added `delay-parallel-pipeline`, whose frozen series are
  `inbox = [5, 4, 3, 2, 1, 0, 0, 0, 0]`,
  `dly = [0, 1, 2, 3, 3, 3, 2, 1, 0]`, and
  `outbox = [0, 0, 0, 0, 1, 2, 3, 4, 5]`.
- **Deferrals:** no random or modifier-driven delay durations, no additional
  delay activation modes, no delay state-origin semantics, and no queue/gate/
  trader work in this increment.

## [Modifier increment] — 2026-06-28

### Additive label and node modifier extension (`version: 1`)

- **Behavior:** `state` connections from pools can now act as modifiers. Label
  modifiers target fixed-integer resource connection ids and update an evolving
  signed rate from the origin pool's per-step `deltaS`; the updated rate is used
  on the next step and is floored at `0` only when used as flow. Node modifiers
  target pool nodes and apply their deltas after the resource commit and before
  recording, clamped at `0`.
- **Schema:** added the structural `modifierLabel` form and widened
  `stateConnection.label` to `conditionLabel | modifierLabel`. `version: 1` is
  retained. Downstream byte-vendored schema copies, especially `sim-engine`, must
  be refreshed for this increment.
- **Connections/validation:** accepted endpoint pairings are now condition-label
  activators (`pool -> source/drain/endCondition`), integer label modifiers
  (`pool -> fixed-integer resource connection id`), and node modifiers
  (`pool -> pool`). Validator rejects endpoint/label mismatches, non-pool
  modifier origins, modifiers on dice/`all` rates, modifier chaining, converter
  targets, and node/connection id collisions in modifier diagrams.
- **Fixtures:** added `engine-of-growth`, `node-modifier-integer`, and the
  anchored `node-modifier-fractional` fixture.
- **Deferrals:** triggers, interval/percentage/decimal modifiers, modifiers on
  dice or `"all"` rates, non-pool modifier origins, modifier chaining, and the
  negative-value pool regime remain out of scope.

## [Activator increment] — 2026-06-28

### Additive source/drain activator extension (`version: 1`)

- **Behavior:** `state` connections from pools can now gate automatic source and
  drain firing. Activators are evaluated before firing against the
  start-of-step snapshot; multiple activators into one source or drain are
  conjunctive. Inhibited nodes stage no flow and consume no PRNG.
- **Connections/validation:** `validate` now accepts `pool → source` and
  `pool → drain` state activators in addition to `pool → endCondition`, while
  preserving the exactly-one inbound state activator rule for endCondition
  nodes. Non-pool origins, unsupported targets, and invalid condition labels are
  rejected.
- **Schema:** description-only refresh for the existing `state` connection and
  `conditionLabel` documentation. No structural or normative schema change;
  `version: 1` is retained. Downstream byte-vendored schema copies must be
  refreshed.
- **Fixtures:** added source-threshold, drain-gate, and conjunction fixtures.
- **Deferrals:** no activator-gated converters or pools, no register,
  converter, or delay origins, no triggers, no modifiers, no ranges, and no new
  label form.

## [End Condition increment] — 2026-06-27

### Additive end-condition/state activator extension (`version: 1`)

- **Schema:** added `type: "endCondition"` nodes with optional `label`, no
  resources/activation/capacity, and `showInChart` restricted to omitted/`false`.
  Existing version-1 diagrams keep their meaning, so the schema still uses
  `version: 1`.
- **Connections/labels:** added `kind: "state"` connections, restricted by
  `validate` to pool-to-endCondition activators. Added `conditionLabel`
  comparison syntax `==`, `!=`, `>=`, `<=`, `>`, `<`, `=`, and bare equality
  over non-negative integer thresholds.
- **Behavior/output:** quick runs now evaluate endCondition activators after
  each step is committed and recorded. A satisfying activator terminates the run,
  includes the terminating step in `series`, and emits optional
  `endConditionId`; absence means the step limit was reached. Same-step ties
  report the lexicographically smallest endCondition node id.
- **Fixture/conformance:** quick fixtures with end conditions may have
  variable-length series (`1..=N+1`) and can set `expect.endConditionId`.
  `conform` diffs adapter `endConditionId` against the fixture expectation.
- **Deferrals:** no `endedBy` wire field, no condition ranges or expression
  grammar, no batch/multiple end-condition aggregation, and no activators that
  gate ordinary node firing.

## [Converter increment] — 2026-06-27

### Additive converter node extension (`version: 1`)

- **Schema:** added `type: "converter"` nodes with required
  `activationMode: "automatic"`, optional `label`, no `resources`/`capacity`,
  and `showInChart` restricted to omitted/`false`. Existing version-1 diagrams
  keep their meaning, so the schema still uses `version: 1`.
- **Connections/validation:** added `pool → converter` and `converter → pool`
  resource endpoint pairs. `validate` requires each converter to have exactly
  one inbound pool input and one outbound pool output, rejects `"all"` on
  converter connections, and counts a pool-to-converter input against the
  existing one-outbound-pull-per-pool rule.
- **Behavior:** converters carry a run-local integer buffer initialized to `0`.
  Each step pulls up to the input label `q` from the origin pool snapshot, uses
  `q` as the conversion requirement, produces `p` output units per conversion in
  the same step, applies output pool capacity, and guards `q == 0` as no pull and
  no conversion.
- **Fixtures:** added converter goldens for a `3 → 1` chain that shrinks total
  resources and for a buffer-waiting case where product appears only after
  several accumulated pulls.

## [Milestone 1] — 2026-06-26

The initial language-neutral contract: the minimal slice needed for
`source → pool` and bathtub-style `source → pool → drain` resource economies.

### Additive Multiple Run fixture/conformance extension (`version: 1`)

- **Fixture format:** `run.mode` now accepts `"multiple"` in addition to
  `"quick"`. Multiple fixtures require `run.iterations >= 1`, use `run.seed` as
  the base seed, and carry `expect.batch` instead of `expect.series`.
- **Seed derivation:** Multiple Run derives per-iteration quick-run seeds with a
  SplitMix64 generator seeded by `run.seed`; base seed `0` yields the same first
  four values as the §4 seed-0 known-answer vector.
- **Batch conformance:** `conform` keeps the frozen adapter boundary quick-only,
  drives the adapter once per derived seed, and exactly diffs the integer batch
  matrix plus per-step integer `min`/`max`/`sum`.
- **Fixtures:** new `monte-carlo-fixed-rate.json` and
  `monte-carlo-d6-source.json` goldens pin seed-independent fixed-rate batches
  and a D6 widening-band batch. No diagram schema/version change; `version`
  remains `1`.

### Additive dice/determinism extension (`version: 1`)

- **Dice labels:** `label` now also accepts `D`, `Dx`, `yD`, and `yDx` forms
  through the additive pattern
  `^(0|[1-9][0-9]*|all|([1-9][0-9]*)?D([1-9][0-9]*)?)$`. Dice labels are valid
  on source-to-pool, pool-to-drain, and pool-to-pool connections. Bare dice
  forms without explicit faces require the new top-level `defaultDie` field.
- **Envelope field:** diagrams may include optional `defaultDie` (integer,
  minimum `1`). This is additive; existing version-1 diagrams keep the same
  meaning and `version` remains `1`.
- **Normative determinism:** `run.seed` now affects dice labels. The contract
  pins SplitMix64, unbiased modulo-rejection die rolls, bytewise origin-node-id
  then connection-id draw order, and known-answer vectors for seed `0`.
- **Validation:** `validate` now rejects duplicate node ids and duplicate
  connection ids; duplicate connection ids are determinism-load-bearing because
  fixed draw order keys on `connection.id`.
- **Fixtures:** new golden fixtures pin `D6`, `2D6`, bare `D` with
  `defaultDie`, two-pool draw order, and one global draw order across source and
  drain categories.

### Schema (`schema/diagram.schema.json`, `version: 1`)

- **Nodes:** `pool`, `source`, and `drain`, discriminated by `type`. Common
  fields are `id`, `type`, optional `label`, and `showInChart` (boolean,
  permitted `true` only on a `pool`). A `source` or `drain` carries
  `activationMode` (const `"automatic"` in M1); a `pool` carries `resources` (a
  closed object keyed by the single implicit color id `"default"`, non-negative
  integer counts) and omits `activationMode`. A `drain` has no `resources` and no
  chartable value series.
- **Connections:** a single `resource` kind with `id`, `kind` (const
  `"resource"`), `originId`, `targetId`, and a flow-rate `label`. The `label` is
  a **JSON string** constrained to non-negative-integer syntax
  (`^(0|[1-9][0-9]*)$`) or the literal `"all"`. `"all"` is valid only on
  pull connections and means the origin pool's full start-of-step snapshot.
  Labels are deliberately strings, not numbers, to reserve the seam
  where a future `sim-expression` grammar widens them.
- **Integer-only:** resource counts and flow rates are non-negative integers;
  fractional values are rejected. `additionalProperties: false` at every level.
- Referential endpoint constraints (source-to-pool, pool-to-drain, or
  pool-to-pool), endpoint-sensitive `"all"` checks, outbound pull cardinality,
  capacity inbound cardinality, and cross-reference checks are enforced by the
  runner's `validate`, not by the JSON Schema (which cannot resolve references
  by value).
- **Additive capacity/pull extension, still `version: 1`:** `pool` nodes now
  accept optional `capacity` (non-negative integer) and `overflowAction`
  (`"block"` or `"drain"`, requiring `capacity`; omitted action defaults to
  block). `pool-to-pool` resource connections are now valid pull connections,
  including `"all"` labels. `validate` rejects resource self-loops, initial
  resources over capacity, more than one outbound pull per origin pool, and more
  than one inbound connection to a capacity pool.

### Behavior — normative M1 step semantic (`docs/contract-m1.md`)

- **Step-index convention:** step 0 is the initial state (no firing); step 1 is
  the first executed step. A run of `N` steps records `N + 1` values per series
  (indices `0..N`).
- **Step semantic:** at each executed step, the runner captures a start-of-step
  pool snapshot, every automatic source pushes its outgoing integer rate into
  the target pool (push-out only, unlimited supply), and every drain pulls from
  its source pool's snapshot. Fixed drain labels pull `min(rate, snapshot)`;
  `"all"` pulls the full snapshot. Pools commit staged inbound minus staged drain
  pulls and clamp defensively at zero. A pool's value is the sum of its
  `resources` counts.
- **Determinism:** fixed/`"all"` diagrams are seed-independent; dice diagrams
  consume `run.seed` through the normative SplitMix64 dice contract. The
  conformance diff is exact and key-set-strict.

### Fixtures & format (`docs/fixture-format.md`, `fixtures/`)

- The fixture format: `{ name, description, diagram, run, expect }`, with closed
  objects. Quick fixtures use `expect.series`; Multiple Run fixtures use
  `expect.batch` with a matrix and exact integer stats. Self-consistency rules
  require expected keys to match the `showInChart` nodes exactly, series rows to
  have length `N + 1`, baselines to equal initial counts, and expected values to
  be non-negative integers.
- **`fixtures/tap-and-bucket.json`** — the golden reference: a `source` (rate
  `1`, automatic) filling a `pool` from `0` over `5` steps, pool series
  **`[0, 1, 2, 3, 4, 5]`**. This exact array is normative.
- **Bathtub fixtures** pin drain behavior: growth `[0, 2, 3, 4, 5, 6]`,
  equilibrium `[0, 1, 1, 1, 1, 1]`, saturation/no-negative behavior, and
  drain-all emptying from the start-of-step snapshot. Their `expect.series`
  includes only charted pools; drains never appear as series keys.
- **Pool pull/capacity fixtures** pin the additive extension: pool-to-pool
  transfer (`A [7, 6, 5, 4, 3, 2, 1, 0, 0]`, `B [0, 1, 2, 3, 4, 5, 6, 7, 7]`),
  capacity block (`A [10, 7, 7, 7]`, `B [0, 3, 3, 3]`), capacity drain
  (`A [10, 5, 0, 0]`, `B [0, 3, 3, 3]`), and source capacity saturation
  (`[0, 2, 4, 5, 5, 5]`).
- **Multiple Run fixtures** pin the additive Monte Carlo contract: fixed-rate
  batches are row-identical and seed-independent; D6 batches derive per-iteration
  seeds from the base seed and exactly compare the matrix plus integer stats.

### Runner (`crates/sim-conform`)

- `validate` (schema + referential + fixture self-consistency, no simulation) and
  `conform` (drive an engine adapter, exact key-set-strict diff against
  `expect.series` or `expect.batch`).
- The **engine-adapter JSON boundary** is frozen: input `{ diagram, run }` with
  `run.mode == "quick"` (never `expect`); output
  `{ series: { <nodeId>: number[] } }` keyed by the `showInChart` nodes, `N + 1`
  entries each. A built-in reference adapter computes the series independently
  from the diagram. Multiple Run is driven by the runner above this boundary.
