# sim-spec Milestone 1 — Fixture File Format

**Status:** normative for Milestone 1 (M1).
**Companion:** `docs/contract-m1.md` (step-index convention §1, M1 step semantic
§2, field table §3, deterministic dice contract §4, engine-adapter JSON contract
§5) and
`schema/diagram.schema.json` (the `diagram` object's schema).

A **fixture** is a single JSON file that pairs an input diagram and its run
parameters with the expected per-step output. It is the unit the conformance
runner consumes:

- `validate <fixture>` checks the fixture is well-formed and internally
  consistent (schema-valid `diagram` + the self-consistency rules below). It does
  **no** simulation and does **not** look at whether `expect` is *behaviorally*
  correct.
- `conform <fixture> --engine <adapter>` runs the fixture through an engine
  adapter and diffs the adapter's actual quick series or Multiple Run batch
  against `expect`, exactly and key-set-strictly (`docs/contract-m1.md` §5).

One fixture = one JSON object with exactly the five top-level keys below. A
fixture is a single UTF-8 `.json` file containing **exactly one** fixture object
(not an array, not multiple concatenated objects).

**Closed objects.** The fixture wrapper and its `run` and `expect` sub-objects
are **closed**: an unknown key at any of these three levels is a `validate`
violation. Serde models them with `#[serde(deny_unknown_fields)]`. This mirrors
the diagram schema's `additionalProperties: false` (`schema/diagram.schema.json`)
so the whole fixture is strict end-to-end and two runners cannot disagree on
whether a stray key is allowed.

**Integer widths.** `run.seed`, `run.steps`, `run.iterations`, every
`expect.series` value, every `expect.batch.series` value, and every
`expect.batch.stats.{min,max,sum}` value are non-negative integers that fit in an
unsigned 64-bit integer (`u64`); a runner MAY model them as `u64`.

## Top-level shape

```json
{
  "name": "tap & bucket",
  "description": "A source (rate 1) fills a pool starting at 0.",
  "diagram": { "...": "a diagram object — see schema/diagram.schema.json" },
  "run": { "mode": "quick", "seed": 0, "steps": 5 },
  "expect": { "series": { "pool": [0, 1, 2, 3, 4, 5] } }
}
```

### Field table

| Field | Required | Type | Meaning |
|-------|:--------:|------|---------|
| `name` | yes | string | Short fixture name (unique within the suite; used in runner output). |
| `description` | yes | string | One-line human description of what the fixture exercises. |
| `diagram` | yes | object | The input diagram. Must validate against `schema/diagram.schema.json`. Its `nodes`/`connections`/fields are defined by `docs/contract-m1.md` §3. |
| `run` | yes | object | Run parameters (see below). |
| `expect` | yes | object | Expected output (see below). |

A fixture file carries **exactly** these five keys; M1 defines no others. (A
runner MAY reject unknown top-level keys; at minimum it does not interpret them.)

### `run` object

| Field | Required | Type | Meaning |
|-------|:--------:|------|---------|
| `mode` | yes | string, `"quick"` or `"multiple"` | Execution mode. `"quick"` is one deterministic single run. `"multiple"` derives per-iteration seeds from `seed` and drives repeated quick runs (`docs/contract-m1.md` §4.1). |
| `seed` | yes | integer ≥ 0 | PRNG seed. In quick mode it is the run seed. In multiple mode it is the base seed used to derive per-iteration seeds. Random labels consume derived quick-run seeds through the deterministic dice contract; fixed/`"all"`-only diagrams are seed-independent. |
| `steps` | yes | integer ≥ 0 | `N`, the number of **executed** steps (steps `1..N`). |
| `iterations` | only when `mode == "multiple"` | integer ≥ 1 | Number of quick-run iterations in the batch. Forbidden when `mode == "quick"`. |

### `expect` object

| Field | Required | Type | Meaning |
|-------|:--------:|------|---------|
| `series` | only when `mode == "quick"` | object `{ <nodeId>: number[] }` | The expected per-step value series, one entry per charted node. |
| `batch` | only when `mode == "multiple"` | object | Expected Multiple Run matrix and per-step stats. |
| `endConditionId` | no; quick mode only | string | Present iff the quick run is expected to terminate via an endCondition; names the firing endCondition node. |

### `expect.batch` object

| Field | Required | Type | Meaning |
|-------|:--------:|------|---------|
| `iterations` | yes | integer ≥ 1 | Must equal `run.iterations`. |
| `series` | yes | object `{ <nodeId>: number[][] }` | Batch matrix keyed by charted node. Row `i` is iteration `i`'s quick-run series. |
| `stats` | yes | object `{ <nodeId>: { "min": number[], "max": number[], "sum": number[], "mean": number[], "median": number[], "std": number[] } }` | Per-step stats over the matrix rows. `min`/`max`/`sum` are exact integers; `mean`/`median`/`std` are finite non-negative numbers compared by `conform` with the `docs/contract-m1.md` §4.1 absolute tolerance. |

## Fixture self-consistency rules (normative)

The diagram JSON Schema validates only the `diagram` object. **Every rule in this
section — the `run`-field constraints and the `expect` rules below — is enforced
by the runner's `validate` command, not by the JSON Schema.** `conform`
additionally diffs the adapter output against `expect.series` or `expect.batch`.

`run` / `expect` shape rules `validate` enforces:

0. **`run.mode` is `"quick"` or `"multiple"`**, **`run.seed` is an integer
   `≥ 0`**, and **`run.steps` (`= N`) is an integer `≥ 0`**. `steps = 0` is legal
   and means a run with no executed steps: each series row is then a **single**
   entry `[baseline]` (the `N + 1 = 1` step-0 value only). `run.iterations` is
   required and `≥ 1` iff `mode == "multiple"`; it is forbidden for `"quick"`.
   `expect.series` is present iff `mode == "quick"`. `expect.batch` is present
   iff `mode == "multiple"`.

Expected output rules:

1. **Key-set = the diagram's `showInChart` nodes, exactly.** `expect.series` in
   quick mode, and both `expect.batch.series` and `expect.batch.stats` in
   multiple mode, have one key per node with `showInChart: true`, and **no other
   keys** — no missing node, no extra node. In M1, only `pool` nodes may be
   charted. A `source`, `drain`, or `converter` carries no held-resource value
   series, may not set `showInChart: true`, and therefore must not appear as an
   expected-output key. This same key-set is what a conforming adapter must emit
   for each quick run, and `conform` compares key-sets strictly — any mismatch is
   a failure. An empty expected object (`{}`) is legal when no node sets
   `showInChart: true`; `conform` then compares empty key-sets and passes
   trivially.

2. **Each unterminated quick series, each batch matrix row, and each stats array
   has `N + 1` entries**, indices `0..N`, where `N = run.steps`. Index 0 is the
   step-0 baseline (initial state, no firing); indices `1..N` are the values
   after each executed step (`docs/contract-m1.md` §1). For quick fixtures whose
   diagram contains an `endCondition`, a series may be shorter: it has `k + 1`
   entries when the run terminates after recording step `k <= N`. `validate`
   accepts lengths `1..=N+1` for such quick fixtures because it does not
   simulate. Activators that gate source/drain firing add no output field and do
   not change this length rule; when no end condition halts the run, activator
   fixtures still use exactly `N + 1` entries. In multiple mode, each matrix has
   exactly `run.iterations` rows, and each `expect.batch.stats.<node>` object
   carries all six arrays: `min`, `max`, `sum`, `mean`, `median`, and `std`.

2a. **`expect.endConditionId`, when present, names an existing `endCondition`
   node and is allowed only in quick mode.** A quick fixture that reaches the
   step limit omits it. Multiple/batch mode with any `endCondition` node is out
   of scope for this increment because variable-length carry-forward aggregation
   is deferred.

3. **`series[node][0]` equals that node's initial held-resource count** — the
   step-0 baseline. For an M1 pool that is the sum of its `resources` counts
   (= `resources["default"]`). E.g. the tap & bucket pool starts at `0`, so
   `series["pool"][0] == 0`. Drains and converters never hold charted resources,
   so this rule is evaluated only for charted pools.

4. **Every series, matrix, and exact stats value is a non-negative integer.**
   Values for series, matrix rows, and `min`/`max`/`sum` stats are JSON numbers
   in integer syntax — no decimal point and no exponent, so `2` is accepted but
   `2.0` is rejected (even though it is mathematically integral), as are
   negatives and non-numbers. `mean`/`median`/`std` stats accept JSON integers and
   finite non-negative floats. (Note: unlike the diagram's flow-rate `label`,
   which is a JSON *string*, expected values are plain JSON *numbers*.)

## Worked example — the tap & bucket fixture

This illustrates the format with the M1 golden case. (The canonical fixture
*file* is authored separately as the golden artifact; this is the format spec,
shown with that example.) A `source` of rate `1` (`automatic`) feeds a `pool`
starting at `0`, run for `5` steps:

```json
{
  "name": "tap & bucket",
  "description": "A source (rate 1, automatic) fills a pool that starts at 0; over 5 steps the pool holds 0,1,2,3,4,5.",
  "diagram": {
    "version": 1,
    "name": "tap & bucket",
    "nodes": [
      { "id": "src", "type": "source", "label": "Tap", "activationMode": "automatic" },
      { "id": "pool", "type": "pool", "label": "Bucket", "showInChart": true, "resources": { "default": 0 } }
    ],
    "connections": [
      { "id": "c1", "kind": "resource", "originId": "src", "targetId": "pool", "label": "1" }
    ]
  },
  "run": { "mode": "quick", "seed": 0, "steps": 5 },
  "expect": { "series": { "pool": [0, 1, 2, 3, 4, 5] } }
}
```

Checks against the rules above: `series` keys `{"pool"}` = the diagram's
`showInChart` set `{"pool"}` ✓; the array has `5 + 1 = 6` entries ✓;
`series["pool"][0] == 0` equals the pool's initial `resources["default"]` ✓; all
values are non-negative integers ✓.

## Worked example — a bathtub fixture with a drain

This illustrates the drain/no-series rule. A source pushes `2` units into a pool
that starts at `3`; an automatic drain pulls `"all"` from the pool's
start-of-step snapshot for two executed steps. Only the pool is charted:

```json
{
  "name": "bathtub all drain",
  "description": "A source fills a pool while an automatic drain pulls the pool's full start-of-step snapshot.",
  "diagram": {
    "version": 1,
    "nodes": [
      { "id": "src", "type": "source", "label": "Tap", "activationMode": "automatic" },
      { "id": "pool", "type": "pool", "label": "Tub", "showInChart": true, "resources": { "default": 3 } },
      { "id": "drain", "type": "drain", "label": "Drain", "activationMode": "automatic" }
    ],
    "connections": [
      { "id": "fill", "kind": "resource", "originId": "src", "targetId": "pool", "label": "2" },
      { "id": "empty", "kind": "resource", "originId": "pool", "targetId": "drain", "label": "all" }
    ]
  },
  "run": { "mode": "quick", "seed": 0, "steps": 2 },
  "expect": { "series": { "pool": [3, 2, 2] } }
}
```

Checks against the rules above: `series` keys `{"pool"}` = the diagram's
`showInChart` set `{"pool"}` ✓; neither `src` nor `drain` appears in
`expect.series` ✓; the array has `2 + 1 = 3` entries ✓; `series["pool"][0] == 3`
equals the pool's initial `resources["default"]` ✓; all values are non-negative
integers ✓.

## Worked example — a Multiple Run fixed-rate fixture

This illustrates the batch format. A source pushes a fixed `2` units per step
into a pool starting at `0`, run for `3` steps and `4` iterations from base seed
`0`. Fixed labels draw no dice, so all rows are identical:

```json
{
  "name": "monte carlo fixed rate",
  "description": "A multiple run with a fixed-rate source; no dice are drawn, so every iteration is identical and seed-independent.",
  "diagram": {
    "version": 1,
    "nodes": [
      { "id": "src", "type": "source", "label": "Tap", "activationMode": "automatic" },
      { "id": "pool", "type": "pool", "label": "Bucket", "showInChart": true, "resources": { "default": 0 } }
    ],
    "connections": [
      { "id": "fill", "kind": "resource", "originId": "src", "targetId": "pool", "label": "2" }
    ]
  },
  "run": { "mode": "multiple", "seed": 0, "steps": 3, "iterations": 4 },
  "expect": {
    "batch": {
      "iterations": 4,
      "series": {
        "pool": [
          [0, 2, 4, 6],
          [0, 2, 4, 6],
          [0, 2, 4, 6],
          [0, 2, 4, 6]
        ]
      },
      "stats": {
        "pool": {
          "min": [0, 2, 4, 6],
          "max": [0, 2, 4, 6],
          "sum": [0, 8, 16, 24]
        }
      }
    }
  }
}
```

Checks against the rules above: `batch.iterations == run.iterations == 4` ✓;
`batch.series` and `batch.stats` keys `{"pool"}` = the diagram's `showInChart`
set `{"pool"}` ✓; the matrix has `4` rows ✓; every row and stats array has
`3 + 1 = 4` entries ✓; every row's first value equals the pool's initial count
`0` ✓; all matrix and `min`/`max`/`sum` stats values are non-negative integers
✓; `mean`/`median`/`std` stats are non-negative finite numbers ✓.

## Relationship to the adapter contract

For quick fixtures, `expect.series` and the adapter's stdout `series`
(`docs/contract-m1.md` §5) have the **same shape and the same key-set**.
`conform` feeds the adapter `{ "diagram": <diagram>, "run": { "mode": "quick",
"seed": <seed>, "steps": <steps> } }` (never `expect`) and then diffs the
adapter's `series` against `expect.series` element-for-element with no tolerance.
For end-conditioned quick fixtures, it also diffs adapter `endConditionId`
against `expect.endConditionId`; both absent means the run reached the step
limit.

For multiple fixtures, the adapter boundary is unchanged: `conform` derives
per-iteration seeds and calls the adapter once per iteration with a quick run.
It collects the returned series into `expect.batch.series`'s matrix shape,
computes exact integer `min`/`max`/`sum` plus tolerated float
`mean`/`median`/`std`, and diffs both matrix and stats element-for-element. A
fixture is thus simultaneously: a `validate` target (well-formedness) and a
`conform` oracle (expected behavior). Growth discipline (`docs/contract-m1.md`
scope guard) applies: new fixtures may only use the M1 surface until later
milestones widen it, each change paired with a schema/behavior changelog entry.
