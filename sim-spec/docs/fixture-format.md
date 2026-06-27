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
- `conform <fixture> --engine <adapter>` runs the fixture's `diagram` + `run`
  through an engine adapter and diffs the adapter's actual series against
  `expect.series`, exactly and key-set-strictly (`docs/contract-m1.md` §5).

One fixture = one JSON object with exactly the five top-level keys below. A
fixture is a single UTF-8 `.json` file containing **exactly one** fixture object
(not an array, not multiple concatenated objects).

**Closed objects.** The fixture wrapper and its `run` and `expect` sub-objects
are **closed**: an unknown key at any of these three levels is a `validate`
violation. Serde models them with `#[serde(deny_unknown_fields)]`. This mirrors
the diagram schema's `additionalProperties: false` (`schema/diagram.schema.json`)
so the whole fixture is strict end-to-end and two runners cannot disagree on
whether a stray key is allowed.

**Integer widths.** `run.seed`, `run.steps`, and every `expect.series` value are
non-negative integers that fit in an unsigned 64-bit integer (`u64`); a runner
MAY model them as `u64`.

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
| `mode` | yes | string, const `"quick"` | Execution mode. M1 supports only `"quick"` — headless single deterministic play (`docs/contract-m1.md` §5). |
| `seed` | yes | integer ≥ 0 | PRNG seed, recorded and passed to the adapter verbatim. Random labels consume this seed through the deterministic dice contract; fixed/`"all"`-only diagrams are seed-independent. |
| `steps` | yes | integer ≥ 0 | `N`, the number of **executed** steps (steps `1..N`). |

### `expect` object

| Field | Required | Type | Meaning |
|-------|:--------:|------|---------|
| `series` | yes | object `{ <nodeId>: number[] }` | The expected per-step value series, one entry per charted node. |

## Fixture self-consistency rules (normative)

The diagram JSON Schema validates only the `diagram` object. **Every rule in this
section — the `run`-field constraints and the `expect.series` rules below — is
enforced by the runner's `validate` command, not by the JSON Schema.** `conform`
additionally diffs the adapter output against `expect.series`.

`run` field rules `validate` enforces:

0. **`run.mode == "quick"`** (the only mode in M1), **`run.seed` is an integer
   `≥ 0`**, and **`run.steps` (`= N`) is an integer `≥ 0`**. `steps = 0` is legal
   and means a run with no executed steps: each series is then a **single** entry
   `[baseline]` (the `N + 1 = 1` step-0 value only).

`expect.series` rules:

1. **Key-set = the diagram's `showInChart` nodes, exactly.** `expect.series` has
   one key per node with `showInChart: true`, and **no other keys** — no missing
   node, no extra node. In M1, only `pool` nodes may be charted. A `source` or
   `drain` carries no held-resource value series, may not set
   `showInChart: true`, and therefore must not appear as an `expect.series` key.
   This same key-set is what a conforming adapter must emit, and `conform`
   compares the two key-sets strictly — any mismatch is a failure. An **empty**
   `expect.series` (`{}`) is legal when no node sets `showInChart: true`;
   `conform` then compares two empty key-sets and passes trivially.

2. **Each series has `N + 1` entries**, indices `0..N`, where `N = run.steps`.
   Index 0 is the step-0 baseline (initial state, no firing); indices `1..N` are
   the values after each executed step (`docs/contract-m1.md` §1).

3. **`series[node][0]` equals that node's initial held-resource count** — the
   step-0 baseline. For an M1 pool that is the sum of its `resources` counts
   (= `resources["default"]`). E.g. the tap & bucket pool starts at `0`, so
   `series["pool"][0] == 0`. Drains never hold resources and are never charted,
   so this rule is evaluated only for charted pools.

4. **Every series value is a non-negative integer.** Values are JSON numbers in
   integer syntax — no decimal point and no exponent, so `2` is accepted but
   `2.0` is rejected (even though it is mathematically integral), as are
   negatives and non-numbers. (Note: unlike the diagram's flow-rate `label`,
   which is a JSON *string*, series values are plain JSON *numbers*.)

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

## Relationship to the adapter contract

`expect.series` and the adapter's stdout `series` (`docs/contract-m1.md` §5) have
the **same shape and the same key-set**. `conform` feeds the adapter exactly
`{ "diagram": <diagram>, "run": <run> }` (never `expect`) and then diffs the
adapter's `series` against `expect.series` element-for-element with no tolerance.
A fixture is thus simultaneously: a `validate` target (well-formedness) and a
`conform` oracle (expected behavior). Growth discipline (`docs/contract-m1.md`
scope guard) applies: new fixtures may only use the M1 surface until later
milestones widen it, each change paired with a schema/behavior changelog entry.
