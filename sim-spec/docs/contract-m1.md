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
that M1 exercises. The original tap-and-bucket shape covers `source` nodes
pushing into `pool` nodes over `resource` connections. The Drain bathtub
extension adds `drain` nodes reached from pools by pool-to-drain `resource`
connections whose flow-rate label is either a non-negative integer string or the
literal string `"all"`. The capacity/overflow extension adds pool-to-pool pull
connections and optional pool capacity with block/drain overflow. Anything
beyond that slice (other node types, other label forms, colors beyond the
implicit default, state connections, randomness) is **out of scope** and must not
be pre-authored.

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
model from `02-simulation-engine.md`. M1 supports the original `source → pool`
topology, the bathtub topology `source → pool → drain`, and pool-to-pool pull
connections with optional capacity on pools. It still has no multi-inbound
capacity contention and no randomness. The step model is therefore still a small
snapshot/stage/commit subset:

**Step 0 (baseline, no firing).**
Record each charted node's initial value. For the M1 `pool`, that is the sum of
its initial `resources` counts (= `resources["default"]`, see §3).

**Each executed step `t ≥ 1`:**

1. Capture the **start-of-step snapshot** of every pool's held resources before
   any source push or drain pull is staged. All flow availability for this step is
   read from that snapshot, not from earlier movements staged in the same step.
2. Every node whose `activationMode` is `"automatic"` fires. In M1 the
   **`source`** and **`drain`** are automatic. `activationMode` is meaningful only
   on those node types (see §3); a `pool` omits it and never fires.
3. A firing **`source`** is **push-out only** with an **unlimited internal
   supply** — it never depletes and never stalls. For each of its outgoing
   `resource` connections, it emits exactly `r` units into the connection's
   target, where `r` is the connection's integer flow rate (the parsed `label`,
   see §3). In M1 each source output targets a pool, and `"all"` is not a valid
   source-to-pool label.
4. A **pull connection** is either pool-to-drain or pool-to-pool. It evaluates
   the connection's flow-rate label against the **origin pool's start-of-step
   snapshot**:
   - an integer label pulls `min(r, snapshot)` units, where `r` is the parsed
     non-negative integer rate;
   - the label `"all"` pulls the origin pool's full start-of-step snapshot.
   A firing **`drain`** is pull-in only and destroys what it pulls. A pool-to-pool
   pull stages accepted units into the target pool and stages the corresponding
   loss from the origin pool.
5. A pool with no `capacity` accepts all inbound. A pool with `capacity` has
   start-of-step free space `capacity - snapshot` clamped at zero. Inbound to
   that pool accepts `min(requested, free)`. With `overflowAction: "block"` (and
   by default when `overflowAction` is omitted), excess is refused and remains in
   the origin pool. With `overflowAction: "drain"`, excess is destroyed: for a
   pool-to-pool pull, the origin loses the full requested amount while the target
   gains only the accepted amount. This means a full drain-overflow target can
   keep draining its origin to zero.
6. Commit all staged source pushes and pulls together. A **`pool`**'s value at
   step `t` equals its value at `t - 1` plus accepted inbound staged this step
   minus outbound staged from that pool this step. Commit code must defensively
   clamp at zero rather than allowing a negative pool value; with the snapshot
   rules above, conforming M1 diagrams should not need that clamp.

A pool's **value at any step** is defined as the **sum of its per-color
`resources` counts**. In M1 the only color is the implicit `"default"`, so a
pool's value equals `resources["default"]`. A drain has no chartable value series
in M1.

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

### Worked instance — bathtub with fixed drain

A `source` (flow rate `2`, `automatic`) feeds a `pool` that starts at `3`, and an
automatic `drain` pulls from that pool at rate `1`, with `run.steps = 3`:

| step | start snapshot | staged flow | pool value |
|-----:|----------------|-------------|-----------:|
| 0 | 3 | baseline, no firing | 3 |
| 1 | 3 | source pushes 2, drain pulls 1 | 4 |
| 2 | 4 | source pushes 2, drain pulls 1 | 5 |
| 3 | 5 | source pushes 2, drain pulls 1 | 6 |

The drain reads the pool's value as it stood at the start of each step. It does
not pull from the source's same-step push.

### Worked instance — bathtub with `all`

A `source` (flow rate `2`, `automatic`) feeds a `pool` that starts at `3`, and an
automatic `drain` pulls from that pool with label `"all"`, with `run.steps = 2`:

| step | start snapshot | staged flow | pool value |
|-----:|----------------|-------------|-----------:|
| 0 | 3 | baseline, no firing | 3 |
| 1 | 3 | source pushes 2, drain pulls 3 | 2 |
| 2 | 2 | source pushes 2, drain pulls 2 | 2 |

`"all"` is therefore the full start-of-step pool snapshot, not "everything after
same-step inbound pushes."

### Worked instance — pool-to-pool transfer

Pool B pulls `1` per step from Pool A, A starts at `7`, B starts at `0`, and
`run.steps = 8`:

| step | A start snapshot | staged flow | A value | B value |
|-----:|-----------------:|-------------|--------:|--------:|
| 0 | 7 | baseline, no firing | 7 | 0 |
| 1 | 7 | B pulls 1 from A | 6 | 1 |
| 2 | 6 | B pulls 1 from A | 5 | 2 |
| 3 | 5 | B pulls 1 from A | 4 | 3 |
| 4 | 4 | B pulls 1 from A | 3 | 4 |
| 5 | 3 | B pulls 1 from A | 2 | 5 |
| 6 | 2 | B pulls 1 from A | 1 | 6 |
| 7 | 1 | B pulls 1 from A | 0 | 7 |
| 8 | 0 | B pulls 0 from A | 0 | 7 |

A series = **`[7, 6, 5, 4, 3, 2, 1, 0, 0]`**; B series =
**`[0, 1, 2, 3, 4, 5, 6, 7, 7]`**.

### Worked instance — capacity with `block`

Pool B has `capacity: 3` and `overflowAction: "block"`. B pulls `5` per step
from A, A starts at `10`, B starts at `0`, and `run.steps = 3`:

| step | staged flow | A value | B value |
|-----:|-------------|--------:|--------:|
| 0 | baseline, no firing | 10 | 0 |
| 1 | B requests 5, accepts 3, refuses 2 | 7 | 3 |
| 2 | B requests 5, accepts 0, refuses 5 | 7 | 3 |
| 3 | B requests 5, accepts 0, refuses 5 | 7 | 3 |

A series = **`[10, 7, 7, 7]`**; B series = **`[0, 3, 3, 3]`**.

### Worked instance — capacity with `drain`

Same as the block case, except B has `overflowAction: "drain"`:

| step | staged flow | A value | B value |
|-----:|-------------|--------:|--------:|
| 0 | baseline, no firing | 10 | 0 |
| 1 | B requests 5, accepts 3, destroys 2 | 5 | 3 |
| 2 | B requests 5, accepts 0, destroys 5 | 0 | 3 |
| 3 | B requests 0, accepts 0, destroys 0 | 0 | 3 |

A series = **`[10, 5, 0, 0]`**; B series = **`[0, 3, 3, 3]`**.

### Worked instance — source to capacity saturation

A source pushes `2` per step into a pool with `capacity: 5`, starting at `0`,
with `run.steps = 5`:

| step | staged flow | pool value |
|-----:|-------------|-----------:|
| 0 | baseline, no firing | 0 |
| 1 | source pushes 2, pool accepts 2 | 2 |
| 2 | source pushes 2, pool accepts 2 | 4 |
| 3 | source pushes 2, pool accepts 1 | 5 |
| 4 | source pushes 2, pool accepts 0 | 5 |
| 5 | source pushes 2, pool accepts 0 | 5 |

Pool series = **`[0, 2, 4, 5, 5, 5]`**.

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

**Version decision for Drain bathtub additions.** Drain nodes, pool-to-drain
resource connections, and the `"all"` flow-rate label are additive to the
original source-to-pool contract: existing version-1 diagrams continue to
validate and keep the same meaning. Schema, fixture, and adapter work therefore
updates the version-1 contract rather than introducing parallel version-2
artifacts, and the schema continues to use `const: 1`. A future change must bump
the version only when an existing valid diagram would be reinterpreted, rejected,
or require migration.

M1 does not define the other fields from `10`
(`settings`/`position`/`flowMode` and any editor-only fields); the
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
| `type` | yes | `"pool"` \| `"source"` \| `"drain"` | The only three node types in M1. |
| `label` | no | string | Display name (human-facing; not the flow-rate label). |
| `activationMode` | source/drain: yes; pool: no | `"automatic"` | How a node is marked automatic. M1 needs only `"automatic"`. Meaningful only on `source` and `drain`; a `pool` omits it. |
| `showInChart` | no | boolean | Chart-recording flag (from `08`). **Schema-owned field.** When omitted it defaults to `false` (not charted). `true` is permitted **only on `pool` nodes** in M1 — a `source` or `drain` carries no value series, so `showInChart: true` on either is rejected. |

### Pool (additional field)

| Field | Required | M1 type / values | Meaning |
|-------|:--------:|------------------|---------|
| `resources` | yes | object `{ "default": <non-negative integer> }` | Initial held counts, keyed by color id. M1 has exactly one implicit color, id **`"default"`** (e.g. `{ "default": 0 }`). The object is **closed**: `"default"` is the only permitted key (`additionalProperties: false`) and it is required. The pool's value is the **sum** of these counts. Keyed-by-color shape matches `10`; later color milestones add keys instead of changing the field's type. |
| `capacity` | no | non-negative integer | Optional maximum total held by the pool. Omitted means unlimited capacity. Initial `resources["default"]` must not exceed capacity. |
| `overflowAction` | no | `"block"` \| `"drain"` | Requires `capacity`. When `capacity` is present and `overflowAction` is omitted, the default action is **`"block"`**. `"block"` refuses excess; `"drain"` destroys excess pulled from a pool origin. |

### Drain (additional constraints)

A `drain` has no `resources` field and never holds resources between steps. It
must not be charted in M1: `showInChart` may be omitted or explicitly `false`,
but `showInChart: true` is rejected. Its only M1 behavior is to pull resources
from a pool through an incoming `resource` connection and destroy them.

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
| `originId` | yes | string | Must reference either a **`source`** for source-to-pool flow or a **`pool`** for pull flow. |
| `targetId` | yes | string | Must reference either a **`pool`** for source-to-pool or pool-to-pool flow or a **`drain`** for pool-to-drain flow. |
| `label` | yes | string matching the broad M1 label pattern (see below) | The flow rate, encoded as a **JSON string**. |

The three valid M1 resource-connection endpoint pairs are **source-to-pool**,
**pool-to-drain**, and **pool-to-pool**. A resource connection whose `originId`
equals `targetId` is a rejected self-loop. The valid endpoint/label combinations
are:

- **source-to-pool:** `label` must be a non-negative integer string matching
  `^(0|[1-9][0-9]*)$`; `"all"` is invalid on source output because a source has
  unlimited supply.
- **pool-to-drain** and **pool-to-pool:** `label` may be either a non-negative integer string matching
  `^(0|[1-9][0-9]*)$` or the literal string `"all"`.

For schema implementation, the copy-pasteable broad M1 label pattern is
`^(0|[1-9][0-9]*|all)$`. JSON Schema owns the closed object shapes, node type
enum, connection kind, and broad label syntax. `validate.rs` owns the
value-based checks that require resolved ids: ids must exist, referenced node
types must match one of the valid endpoint pairs, self-loops are rejected,
`"all"` must be rejected unless the resolved endpoint pair is a pull, each pool
may have **at most one** outbound pull resource connection, each capacity pool may
have **at most one** inbound resource connection, and initial resources must not
exceed declared capacity.

### M1 topology cardinality

M1 accepts the following topology family:

- one or more `source` nodes;
- one or more `pool` nodes;
- zero or more `drain` nodes;
- every `resource` connection is source-to-pool, pool-to-drain, or pool-to-pool;
- every `source` has at least one outbound source-to-pool connection and no
  inbound resource connections;
- every `drain` has at least one inbound pool-to-drain connection and no outbound
  resource connections;
- every `pool` may have any number of inbound source-to-pool or pool-to-pool
  connections unless it declares capacity;
- every pool with `capacity` may have at most one inbound resource connection;
- every `pool` may have at most one outbound pull connection.

The canonical tap-and-bucket fixture is the smallest no-drain member of this
family. The canonical bathtub fixture is the smallest drain member: one source,
one pool, one drain, one source-to-pool connection, and one pool-to-drain
connection. `validate.rs` owns these cardinality and reachability checks because
JSON Schema cannot prove them by id reference.

**The flow-rate `label` is a JSON string, not a JSON number.** It is either the
literal `"all"` or a non-negative integer string matching `^(0|[1-9][0-9]*)$`
(no leading zeros except the literal `"0"`; no sign; no fraction). Implementors
parse an integer label to obtain the fixed rate `r`; `"all"` means the full
start-of-step snapshot available at the origin pool and is valid for
pull connections. Source-to-pool `"all"` is invalid. This deliberately
matches the canonical raw-text `label` field in `04`/`05`/`10` and **reserves the
seam** where a future `sim-expression` grammar widens the label to full
expressions. Moving from string→number later would be a breaking schema change,
so the string form is pinned now. (`04-connections.md`: an absent label defaults
to rate `1`; M1 does **not** rely on that default — the schema makes `label`
**required**, rejecting an absent label, and fixtures always state it explicitly.)

**Integer-only except `all`.** All resource counts are non-negative integers, and
fixed-rate labels are non-negative integer strings. Fractional values are
rejected by the schema. The literal label `"all"` is the only non-integer M1
flow-rate form.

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

### Canonical bathtub fixture shape

For the `"all"` worked instance above, the fixture's `expect.series` contains
only the pool. The source and drain are not charted and therefore do not appear
as series keys:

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

Downstream validation tests for the drain extension should include rejections for
`resources` on a drain; `showInChart: true` on a drain; a drain key in
`expect.series`; source-to-pool with label `"all"`; pool-to-source,
source-to-drain, drain-to-pool, and drain-to-source endpoints; a source with an
inbound resource connection; a drain with an outbound resource connection; and
more than one outbound pull connection from the same pool; and more than one
inbound connection to a capacity pool.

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
  no less. For tap & bucket and bathtub fixtures, only pools can appear in
  `series`; a `source` or `drain` has no series.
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
all an adapter needs to satisfy this contract for tap-and-bucket and bathtub
fixtures.

---

## Scope guard

If any proposed M1 work would introduce another node type beyond `source`,
`pool`, and `drain`; another flow-rate label form beyond non-negative integer
strings and `"all"`; multi-inbound capacity contention; additional colors; state
connections; or random behavior, it does **not** belong to M1 — drop it. The
surface grows one small behavior slice at a time, in lockstep with the engine
that implements it, so the conformance suite stays green and meaningful. Changes
to anything pinned in this document require a deliberate edit plus a
schema/behavior changelog entry.
