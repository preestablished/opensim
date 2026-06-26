# sim-spec Milestone 1 — Normative Contract

**Status:** normative for Milestone 1 (M1).
**Audience:** authors of the M1 JSON Schema, the tap & bucket fixture, the
conformance runner, and the built-in reference adapter — plus any future
`sim-engine` adapter that must pass the M1 conformance suite.

This document is the **single source of truth the schema, fixtures, and reference
adapter are written _against_**. It is an *input* to those tasks, not a summary
produced after them. When this document and an implementation disagree, this
document wins (and the implementation is a bug) — unless this document is itself
changed through a deliberate edit recorded in the schema/behavior changelog.

It is derived from the behavioral specification under `docs/simulation/`
(`02-simulation-engine.md`, `03-nodes.md`, `04-connections.md`,
`05-labels-and-expressions.md`, `08-charts-and-output.md`,
`10-data-model-and-persistence.md`) and pins the **minimal slice** of that spec
that M1 exercises. M1 covers exactly one `source`, one `pool`, and one `resource`
connection between them. Anything beyond that slice (other node types, other
label forms, capacity, colors beyond the implicit default, state connections,
randomness) is **out of scope** and must not be pre-authored.

---

## 1. Step-index convention

The convention is normative and matches `02-simulation-engine.md` (§"Step index"):

- **Step 0 is the initial state.** No node fires at step 0. Step 0 records the
  diagram's starting sample — each charted node's initial value — as the baseline.
- **Step 1 is the first executed step.** It is the first step in which automatic
  nodes fire.
- A run of `run.steps = N` executes steps `1..N`. Because step 0 is recorded as
  the baseline in addition to the `N` executed steps, **each recorded series has
  `N + 1` entries, indexed `0..N`.**
- `series[i]` is the charted node's value **after** step `i` has been committed
  (`series[0]` is the pre-execution baseline).

This `N + 1` length is a hard rule: a series of any other length is a fixture or
adapter error.

---

## 2. Normative M1 step semantic

This is the rule the reference adapter and any future engine adapter must
implement. The tap & bucket series `[0, 1, 2, 3, 4, 5]` is one *instance* of this
rule, not the rule itself — implement from the rule, do not curve-fit the array.

M1 uses only the directly-observable subset of the two-phase synchronous step
model from `02-simulation-engine.md`. M1 has a single `source → pool` topology
with no capacity, no contention, and no randomness, so the full snapshot/stage/
commit machinery collapses to the following:

**Step 0 (baseline, no firing).**
Record each charted node's initial value. For the M1 `pool`, that is the sum of
its initial `resources` counts (= `resources["default"]`, see §3).

**Each executed step `t ≥ 1`:**

1. Every node whose `activationMode` is `"automatic"` fires. In M1 only the
   **`source`** is automatic and `activationMode` is meaningful only on the
   source (see §3; a `pool` omits `activationMode`). A `pool` therefore never
   "fires" — it has no outgoing resource connection and pushes nothing; its value
   changes only by receiving inbound resources. (Equivalently: were a pool ever
   marked `automatic`, its firing would be a defined **no-op** in M1.)
2. A firing **`source`** is **push-out only** with an **unlimited internal
   supply** — it never depletes and never stalls. For each of its outgoing
   `resource` connections, it emits exactly `r` units into the connection's
   target, where `r` is the connection's integer flow rate (the parsed `label`,
   see §3). M1 sources have exactly one outgoing connection.
3. A **`pool`**'s value at step `t` equals its value at `t − 1` plus the **net
   inbound** resources delivered to it during step `t`. "Net inbound" is the sum
   of all units emitted into the pool this step; in the single-source M1 topology
   that is exactly the source's rate `r` (so for tap & bucket, `+1` per step).
   There is **no capacity limit** in M1, so inbound is never clamped.

A pool's **value at any step** is defined as the **sum of its per-color
`resources` counts**. In M1 the only color is the implicit `"default"`, so a
pool's value equals `resources["default"]`.

**Determinism.** M1 has no random label forms, so the run is fully deterministic.
`run.seed` is **recorded but does not affect output** — a conforming adapter must
produce identical series regardless of the seed value. The conformance diff is
**exact** (no numeric tolerance).

### Worked instance — tap & bucket

A `source` (flow rate `1`, `automatic`) feeds a `pool` that starts at `0`, with
`run.steps = 5`:

| step | event | pool value |
|-----:|-------|-----------:|
| 0 | baseline, no firing | 0 |
| 1 | source emits 1 → pool | 1 |
| 2 | source emits 1 → pool | 2 |
| 3 | source emits 1 → pool | 3 |
| 4 | source emits 1 → pool | 4 |
| 5 | source emits 1 → pool | 5 |

Pool series = **`[0, 1, 2, 3, 4, 5]`** (6 = N+1 entries). This is *the* golden
reference for M1.

---

## 3. Field-name table (pinned)

These names are frozen for M1 and are what downstream repos cross-reference.
They follow `10-data-model-and-persistence.md`; M1 uses the subset below and
**nothing else**. Implementations must use these exact names and casing.

The **Required** column states M1 cardinality: `yes` = the schema mandates the
field; `no` = optional/absent permitted. Unless a field is listed for an object
below, it is **not** part of that object in M1 and the schema rejects unknown
properties (`additionalProperties: false` at every level).

### Diagram envelope (M1)

The element tables below live inside a top-level `diagram` object with this exact
shape. Node and connection objects are held in two arrays under the fixed keys
`nodes` and `connections` (matching `10-data-model-and-persistence.md`):

| Field | Required | M1 type / values | Meaning |
|-------|:--------:|------------------|---------|
| `version` | yes | integer (`1` for M1) | Schema/data version; pinned for migrations (`10`). |
| `nodes` | yes | array of **Node** objects | All nodes (see Node / Pool tables). |
| `connections` | yes | array of **Resource connection** objects | All connections. |
| `id` | no | string | Diagram id; ignored by the M1 step semantic if present. |
| `name` | no | string | Human diagram name; ignored by the step semantic. |

**Version decision for future Drain bathtub additions.** The planned
bathtub-style Drain milestone adds drain nodes, pool-to-drain resource
connections, and the future `all` flow-rate label only when their node,
connection, label, and step semantics are added explicitly below. When that
additive milestone is introduced, schema, fixture, and adapter work should
update the version-1 contract rather than introduce parallel version-2 artifacts,
provided existing version-1 diagrams continue to validate and keep the same
meaning. The schema therefore continues to use `const: 1`. A future change must
bump the version only when an existing valid diagram would be reinterpreted,
rejected, or require migration.

M1 does not define the other fields from `10`
(`settings`/`position`/`flowMode`/`capacity` and any editor-only fields); the
schema **rejects** them under `additionalProperties: false`. (The optional
top-level `id`/`name` above are the exception: permitted but ignored by the M1
step semantic.) The complete canonical tap & bucket `diagram`
object is shown in §"Canonical tap & bucket diagram" below — schema (gk5),
fixture (5l9), and adapter (zkg) authors should treat that literal as the one
canonical structure rather than each inventing one.

### Node (M1 subset)

| Field | Required | M1 type / values | Meaning |
|-------|:--------:|------------------|---------|
| `id` | yes | string | Unique node id, referenced by connections. |
| `type` | yes | `"pool"` \| `"source"` | The only two node types in M1. |
| `label` | no | string | Display name (human-facing; not the flow-rate label). |
| `activationMode` | source: yes; pool: no | `"automatic"` | How a node is marked automatic. M1 needs only `"automatic"`. Meaningful only on a `source` (which is automatic); a `pool` omits it. |
| `showInChart` | no | boolean | Chart-recording flag (from `08`). **Schema-owned field.** When omitted it defaults to `false` (not charted). `true` is permitted **only on `pool` nodes** in M1 — a `source` carries no value series, so `showInChart: true` on a `source` is rejected. |

### Pool (additional field)

| Field | Required | M1 type / values | Meaning |
|-------|:--------:|------------------|---------|
| `resources` | yes | object `{ "default": <non-negative integer> }` | Initial held counts, keyed by color id. M1 has exactly one implicit color, id **`"default"`** (e.g. `{ "default": 0 }`). The object is **closed**: `"default"` is the only permitted key (`additionalProperties: false`) and it is required. The pool's value is the **sum** of these counts. Keyed-by-color shape matches `10`; later color milestones add keys instead of changing the field's type. |

> **Note on the default color id.** `10-data-model-and-persistence.md` illustrates
> a multi-color palette whose example default color has id `"black"`. M1 does not
> define a palette; it pins a single implicit color whose id is the literal string
> **`"default"`**. Downstream M1 artifacts (schema, fixtures, adapter) use
> `"default"`.

### Resource connection (M1 subset)

| Field | Required | M1 type / values | Meaning |
|-------|:--------:|------------------|---------|
| `id` | yes | string | Unique connection id. |
| `kind` | yes | `"resource"` | The only connection kind in M1. |
| `originId` | yes | string | Must reference a **`source`** node (M1 endpoint constraint). |
| `targetId` | yes | string | Must reference a **`pool`** node (M1 endpoint constraint). |
| `label` | yes | string matching `^(0\|[1-9][0-9]*)$` | The integer flow rate, encoded as a **JSON string** (see below). |

**The flow-rate `label` is a JSON string, not a JSON number.** It is constrained
to non-negative-integer syntax by the pattern `^(0|[1-9][0-9]*)$` (no leading
zeros except the literal `"0"`; no sign; no fraction). Implementors parse the
string to obtain the integer rate `r`. This deliberately matches the canonical
raw-text `label` field in `04`/`05`/`10` and **reserves the seam** where a future
`sim-expression` grammar widens the label to full expressions. Moving from
string→number later would be a breaking schema change, so the string form is
pinned now. (`04-connections.md`: an absent label defaults to rate `1`; M1 does
**not** rely on that default — the schema makes `label` **required**, rejecting an
absent label, and fixtures always state it explicitly.)

**Integer-only.** All resource counts and flow rates are non-negative integers.
Fractional values are rejected by the schema.

### Canonical tap & bucket diagram

This is the exact `diagram` object the golden fixture carries and the one
structure schema/fixture/adapter authors should mirror. The `source` omits
`resources` and `showInChart`; the `pool` sets `showInChart: true` and starts at
`0`; the connection's `label` is the string `"1"`.

```json
{
  "version": 1,
  "name": "tap & bucket",
  "nodes": [
    { "id": "src", "type": "source", "label": "Tap", "activationMode": "automatic" },
    { "id": "pool", "type": "pool", "label": "Bucket", "showInChart": true, "resources": { "default": 0 } }
  ],
  "connections": [
    { "id": "c1", "kind": "resource", "originId": "src", "targetId": "pool", "label": "1" }
  ]
}
```

---

## 4. Engine-adapter JSON contract (frozen)

The conformance runner checks an engine by driving an **adapter**: a subprocess
that reads JSON on stdin and writes JSON on stdout, so an engine in **any**
language can be tested. An in-process Rust trait mirrors the same shapes. This
boundary is **frozen now** — downstream repos depend on it.

### Input — adapter stdin

Exactly the fixture's `diagram` and `run` blocks, passed **verbatim**:

```json
{
  "diagram": { "...": "the fixture's diagram object" },
  "run": { "mode": "quick", "seed": 0, "steps": 5 }
}
```

- `run.mode` is the string `"quick"` for M1 (headless single deterministic play);
  it is the only legal value.
- `run.seed` is a non-negative integer; `run.steps` is a non-negative integer
  (`= N`, the number of executed steps). Both are required in a fixture's `run`
  block and are passed through verbatim.
- The adapter **never** receives `expect`. A green `conform` must be a real
  computation, not an echo of the expected answer.

### Output — adapter stdout

The **same shape** as a fixture's `expect.series`:

```json
{
  "series": { "<nodeId>": [0, 1, 2, 3, 4, 5] }
}
```

- `series` is keyed by **exactly** the diagram's `showInChart` nodes — no more,
  no less. (For tap & bucket: only the pool; the `source` has no series.)
- Each array carries the **`N + 1`** step-0-baseline entries (indices
  `0..run.steps`), per §1.

### Diff rule (`conform`)

`conform` compares the adapter's `series` against the fixture's `expect.series`:

- **Key-set-strict:** the adapter's series key-set must **equal** `expect.series`'s
  key-set. Any extra or missing `nodeId` is a conformance failure.
- **Exact values:** every array must match element-for-element, same length, no
  numeric tolerance.

### Determinism restated

Because M1 has no randomness, an adapter must return the same `series` for any
`seed`. `seed` is part of the contract (recorded, passed through) but does not
influence M1 output.

### Failure signaling

The success path (stdin/stdout shapes above) is frozen here. The adapter
**error/exit-code convention** — how an adapter reports it could not produce a
series, and how the runner surfaces a malformed/absent adapter output as a
non-zero `conform` exit — is defined by the engine-adapter interface task
(`sim-spec-qpi`), not pinned in this note. A well-formed success run on stdout is
all an adapter needs to satisfy this contract for the tap & bucket fixture.

---

## Scope guard

If any proposed M1 work would introduce a second node type, a second label form,
capacity logic, additional colors, state connections, or random behavior, it does
**not** belong to M1 — drop it. The surface grows **one node type at a time** in
later milestones, in lockstep with the engine that implements it, so the
conformance suite stays green and meaningful. Changes to anything pinned in this
document require a deliberate edit plus a schema/behavior changelog entry.
