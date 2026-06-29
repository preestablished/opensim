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
connections and optional pool capacity with block/drain overflow. The Converter
extension adds a single-input/single-output `converter` that pulls from one pool,
carries an internal buffer, and produces to one pool in the same step. The End
Condition extension adds pool-to-endCondition state activators that can terminate
a quick run after the first satisfying committed step. The Activator extension
also lets pool-to-source and pool-to-drain state activators gate whether those
automatic nodes fire during a step. The Modifier extension adds pool-origin
state modifiers: label modifiers target fixed-integer resource connection rates,
and node modifiers target pool values. The passive Register extension adds a
`register` node that evaluates a single-letter-input formula in step 2 and can
drive source, automatic drain, or endCondition activators. Anything beyond that
slice (other node types, label forms other than integers/`"all"`/dice/comparison
activators/signed modifiers/single-letter register inputs, colors beyond the
implicit default, state connections other than pool-to-source/pool-to-drain/
pool-to-endCondition/register-to-source/register-to-drain/register-to-
endCondition activators plus pool-origin label and node modifiers and
pool-to-register inputs, `flowMode`, multi-input/output converters, converter
charting, `"all"` on converter connections, activator-gated converters or pools,
interactive registers, register-to-register inputs, register dependency ordering,
or batch end-condition aggregation) is **out of scope** and must not be
pre-authored.

---

## 1. Step-index convention

The convention is normative and matches `02-simulation-engine.md` (§"Step index"):

- **Step 0 is the initial state.** No node fires at step 0. Step 0 records the
  diagram's starting sample — each charted node's initial value — as the baseline.
- **Step 1 is the first executed step.** It is the first step in which automatic
  nodes fire.
- A run of `run.steps = N` executes steps `1..N` unless an end condition halts
  the run earlier. Because step 0 is recorded as the baseline in addition to the
  `N` executed steps, **each recorded series has `N + 1` entries, indexed
  `0..N`, for an unterminated run.**
- `series[i]` is the charted node's value **after** step `i` has been committed
  (`series[0]` is the pre-execution baseline).

For a run terminated by an end condition at step `k <= N`, every series has
`k + 1` entries, indices `0..k`. The terminating step is recorded before the
run halts.

---

## 2. Normative M1 step semantic

This is the rule the reference adapter and any future engine adapter must
implement. The tap & bucket series `[0, 1, 2, 3, 4, 5]` is one *instance* of this
rule, not the rule itself — implement from the rule, do not curve-fit the array.

M1 uses only the directly-observable subset of the two-phase synchronous step
model from `02-simulation-engine.md`. M1 supports the original `source → pool`
topology, the bathtub topology `source → pool → drain`, pool-to-pool pull
connections with optional capacity on pools, and the single-input/single-output
converter topology `pool → converter → pool`, the fixed-step automatic delay
topology `pool → delay → pool`, plus passive registers that read pool inputs and
drive activators. It still has no multi-inbound capacity contention. The step
model is therefore still a small snapshot/stage/commit subset:

**Step 0 (baseline, no firing).**
Record each charted node's initial value. For the M1 `pool`, that is the sum of
its initial `resources` counts (= `resources["default"]`, see §3). For the M1
`delay`, that is its initial in-process count, always `0` because delay contents
reset at the start of every run.

**Each executed step `t ≥ 1`:**

1. Capture the **start-of-step snapshot** of every pool's held resources before
   any source push or drain pull is staged. All flow availability for this step is
   read from that snapshot, not from earlier movements staged in the same step.
2. Evaluate every passive `register` against the start-of-step snapshot before
   eligibility or flow. Each inbound pool-to-register state connection is labelled
   by a distinct single lowercase letter (`a`, `b`, ...), and those letters bind
   to the origin pools' start-of-step snapshot values. The M1 formula grammar is
   exactly a conjunction of one or more comparison terms:
   `VAR OP INT (and VAR OP INT)*`, where `VAR` is a single lowercase letter,
   `OP` is one of `==`, `!=`, `<`, `<=`, `>`, or `>=`, and `INT` is an integer
   literal. Variable values are truncated toward zero before comparison. The
   register exposes numeric boolean output: `1` when every comparison holds, else
   `0`. A register's value is fixed for the whole step once computed; it is not
   recomputed after resource commit or modifiers. Therefore an activator or
   endCondition reading a register reacts to the inputs' start-of-step values,
   creating deliberate one-step control latency. Step 0 records a passive
   register baseline computed from the initial snapshot.
3. Identify every node whose `activationMode` is `"automatic"`. In M1 the
   **`source`**, automatic **`drain`**, **`converter`**, and **`delay`** may fire
   in the automatic pass. Sources and automatic drains may be activator-gated; a
   delay is not a valid activator target in this increment. A drain whose
   `activationMode` is `"passive"` never fires automatically: it stages no pull
   during ordinary pull staging unless a trigger fires it later in the same
   step. `activationMode` is meaningful only on sources, drains, converters, and
   delays (see §3); a `pool` omits it and never fires.
4. Evaluate inbound state activators that target **`source`** or automatic
   **`drain`** nodes against the start-of-step snapshot. Each activator's origin
   must be a pool or register. A pool-origin activator reads that origin pool's
   start-of-step snapshot value; a register-origin activator reads the register
   value computed in step 2. A source or automatic drain with one or more
   activators fires this step iff **all** its activators evaluate true; a source
   or automatic drain with no activators fires unconditionally. Inhibition only
   suppresses that node's firing for this step: it stages no flow, changes no
   values directly, and consumes no PRNG. Passive drains do not accept
   activators.
5. A firing **`source`** is **push-out only** with an **unlimited internal
   supply** — it never depletes and never stalls. For each of its outgoing
   `resource` connections, it emits exactly `r` units into the connection's
   target, where `r` is the connection's evaluated flow rate (the parsed
   `label`, see §3 and §4). In M1 each source output targets a pool, and `"all"`
   is not a valid source-to-pool label.
6. A **pull connection** is pool-to-drain, pool-to-pool, pool-to-converter, or
   pool-to-delay.
   It evaluates the connection's flow-rate label against the **origin pool's
   start-of-step snapshot**:
   - an integer label pulls `min(r, snapshot)` units, where `r` is the parsed
     non-negative integer rate;
   - the label `"all"` pulls the origin pool's full start-of-step snapshot
     (only valid for pool-to-drain and pool-to-pool).
   A firing automatic **`drain`** is pull-in only and destroys what it pulls. A
   pool-to-pool pull stages accepted units into the target pool and stages the
   corresponding loss from the origin pool. For trigger origins, satisfaction is
   measured on the accepted amount delivered into the origin pool: the origin's
   single inbound fixed-integer pull is satisfied when the accepted amount equals
   that connection's evaluated fixed integer rate.
7. A **`converter`** is automatic and has exactly one pool input and one pool
   output. Let `q` be the evaluated input label and `p` the evaluated output
   label. The input `q` is both the per-step pull cap and the per-conversion
   requirement. The converter's integer buffer starts at `0` at the beginning of
   every run and is committed state across steps. For each step, it pulls
   `pulled = min(q, origin_pool_snapshot)` from its input pool, or `0` when
   `q == 0`; computes `buffer_after = buffer + pulled`; computes
   `conversions = buffer_after / q` by integer division, or `0` when `q == 0`;
   stages `conversions * p` inbound to the output pool in the same step; and
   commits `buffer = buffer_after - conversions * q`. Converter output obeys the
   target pool's capacity rule below. A converter has no chartable value series.
8. A **`delay`** is automatic and has exactly one pool input and one pool output.
   Let `r` be the fixed non-negative integer input label and `d` be the fixed
   positive integer output label. The output label is a **steps** value, not a
   flow rate. At run start, the delay's per-cohort buffer is empty. During flow
   resolution at step `t`, the delay pulls `min(r, origin_pool_snapshot)` from
   the input pool and records those admitted units as a cohort maturing at step
   `t + d`. During commit, the delay releases the cohort admitted exactly `d`
   steps earlier into its output pool, clamped by that pool's capacity; units
   beyond free capacity are dropped. A resource admitted at step `t` first
   appears in the output pool's recorded value at step `t + d`. After commit,
   the delay advances its internal clock once. A delay's chartable value is its
   current in-process count after releases and admissions for the committed
   step. Delay values are not valid state-connection origins in this M1 slice.
9. Propagate trigger state connections after resource staging and before
   modifiers. A trigger's origin is a pool whose single inbound resource pull
   connection is its input. A forward trigger (`*`) fires its target passive
   drain when that input is satisfied; a reverse trigger (`!`) fires it when the
   input is not fully satisfied (`delivered < rate`, including `0`). A fired
   passive drain pulls from its own input pool against the same start-of-step
   snapshot, exactly like an automatic drain would, and stages that outbound
   destruction in the current step. Each passive drain fires at most once per
   step. Trigger labels consume no PRNG, are not driven by `deltaS`, and are not
   deferred to the next step.
10. Apply pool capacity/overflow and commit all staged source pushes and pulls
   together. A pool with no `capacity` accepts all inbound. A pool with
   `capacity` has
   start-of-step free space `capacity - snapshot` clamped at zero. Inbound to
   that pool accepts `min(requested, free)`. With `overflowAction: "block"` (and
   by default when `overflowAction` is omitted), excess is refused and remains in
   the origin pool. With `overflowAction: "drain"`, excess is destroyed: for a
   pool-to-pool pull, the origin loses the full requested amount while the target
   gains only the accepted amount. This means a full drain-overflow target can
   keep draining its origin to zero.
   A **`pool`**'s value at step `t` equals its value at `t - 1` plus accepted
   inbound staged this step minus outbound staged from that pool this step.
   Commit code must defensively clamp at zero rather than allowing a negative
   pool value; with the snapshot rules above, conforming M1 diagrams should not
   need that clamp.
11. Compute modifier effects from this step's resource-committed values. For a
   modifier whose origin pool is `S`, define
   `deltaS(t) = committed_value(end of step t) - snapshot_value(start of step t)`.
   A **label modifier** is a `state` connection from a pool to a resource
   connection id. Its label is an integer modifier `+`, `-`, `+x`, or `-x`.
   The target resource connection has an evolving signed integer rate `L`,
   initialized from that connection's fixed non-negative integer label. After
   step `t`, update `L = L + sum(M * deltaS(t))`; the updated value is used as
   the flow rate on the next step. When used as a flow rate, negative `L` is
   floored at `0`, but the signed `L` value is retained so it can recover. A
   **node modifier** is a `state` connection from a pool to a pool. Its label is
   an integer modifier or one of the anchored fractional forms. Apply
   `N = N + sum(M * deltaS(t))` to the target pool after the resource commit and
   before recording, clamped at `0`, so `series[t]` includes the modifier delta
   and the first possible modifier contribution appears at `series[1]`. Modifiers
   consume no PRNG. To avoid classification ambiguity for label-modifier
   targets, any diagram containing a modifier must have disjoint node ids and
   connection ids; a modifier target resolves to a resource connection only when
   no node has that id. Modifier chaining is out of scope: a modifier origin pool
   must not itself be the target of a node modifier.
12. Record the committed value for every charted node. Then evaluate every
   `endCondition` activator. Pool-origin endCondition activators read the
   committed pool value after recording; register-origin endCondition activators
   read the step-2 register value fixed for this step. If any activator is true,
   the run halts immediately after recording step `t`. Multiple same-step fires
   are resolved by reporting the lexicographically smallest endCondition node id.

A pool's **value at any step** is defined as the **sum of its per-color
`resources` counts**. In M1 the only color is the implicit `"default"`, so a
pool's value equals `resources["default"]`. A delay's value is its current
in-process count after commit. A drain has no chartable value series in M1.

### Worked instance — win/lose race end condition

Pool A receives `2` per step and Pool B receives `1` per step. End condition
`ecA` watches `poolA >= 5`; `ecB` watches `poolB >= 5`; `run.steps = 10`.

| step | poolA | poolB | end-condition check |
|-----:|------:|------:|---------------------|
| 0 | 0 | 0 | baseline, no check |
| 1 | 2 | 1 | neither true |
| 2 | 4 | 2 | neither true |
| 3 | 6 | 3 | `ecA` true, halt after recording |

`poolA` series = **`[0, 2, 4, 6]`**; `poolB` series =
**`[0, 1, 2, 3]`**; adapter output includes **`"endConditionId": "ecA"`**.

### Worked instance — activator-gated source threshold

Source `feeder` pushes `1` per step into pool `gauge`. A state activator
`gauge >= 4` targets source `tap`, and `tap` pushes `1` per step into pool
`out` only on steps where that activator passes. `run.steps = 8`.

The activator is evaluated at step 3 against the start-of-step snapshot, before
any same-step source push is staged. It is therefore false through step 4: step 4
starts with `gauge == 3`, then commits to `4`, but `tap` remains inhibited for
that step. The first `tap` fire is step 5, whose start snapshot has
`gauge == 4`.

| step | gauge snapshot | step-3 activator `gauge >= 4` | tap firing | gauge value | out value |
|-----:|---------------:|-------------------------------|------------|------------:|----------:|
| 0 | baseline | no check | no firing | 0 | 0 |
| 1 | 0 | false | inhibited | 1 | 0 |
| 2 | 1 | false | inhibited | 2 | 0 |
| 3 | 2 | false | inhibited | 3 | 0 |
| 4 | 3 | false | inhibited | 4 | 0 |
| 5 | 4 | true | fires | 5 | 1 |
| 6 | 5 | true | fires | 6 | 2 |
| 7 | 6 | true | fires | 7 | 3 |
| 8 | 7 | true | fires | 8 | 4 |

`gauge` series = **`[0, 1, 2, 3, 4, 5, 6, 7, 8]`**; `out` series =
**`[0, 0, 0, 0, 0, 1, 2, 3, 4]`**. This step-3 activator check is distinct from
the step-8 end-condition check above, which reads committed values after
recording and may halt the run.

### Worked instance — forward trigger fires passive drain

Pool `r` starts at `5`, pool `m` starts at `0`, and pool `t` starts at `12`.
Resource connection `pull_rm` pulls `1` from `r` to `m`. Passive drain `bleed`
has resource connection `empty_t`, pulling `2` from `t`. State connection `trig`
is `m -> bleed` with label `*`; `run.steps = 7`.

Each step reads the same start snapshot for both `pull_rm` and the triggered
drain. While `r` has at least `1`, `pull_rm` accepts `1`, so trigger origin `m`
is satisfied and `bleed` fires once that step. When `r` is empty, `pull_rm`
accepts `0`, so the forward trigger does not fire.

| step | `r` snapshot | accepted into `m` | trigger fires | `t` drained | recorded `r` | recorded `m` | recorded `t` |
|-----:|-------------:|------------------:|---------------|------------:|-------------:|-------------:|-------------:|
| 0 | baseline | none | no firing | 0 | 5 | 0 | 12 |
| 1 | 5 | 1 | yes | 2 | 4 | 1 | 10 |
| 2 | 4 | 1 | yes | 2 | 3 | 2 | 8 |
| 3 | 3 | 1 | yes | 2 | 2 | 3 | 6 |
| 4 | 2 | 1 | yes | 2 | 1 | 4 | 4 |
| 5 | 1 | 1 | yes | 2 | 0 | 5 | 2 |
| 6 | 0 | 0 | no | 0 | 0 | 5 | 2 |
| 7 | 0 | 0 | no | 0 | 0 | 5 | 2 |

`r` series = **`[5, 4, 3, 2, 1, 0, 0, 0]`**; `m` series =
**`[0, 1, 2, 3, 4, 5, 5, 5]`**; `t` series =
**`[12, 10, 8, 6, 4, 2, 2, 2]`**.

### Worked instance — reverse trigger fires passive drain

Use the same diagram as the forward trigger instance, except `trig` has label
`!` and `run.steps = 8`. The reverse trigger fires only when `pull_rm` fails to
deliver its full fixed rate. That first happens on step 6, when `r`'s start
snapshot is `0`.

| step | `r` snapshot | accepted into `m` | trigger fires | `t` drained | recorded `r` | recorded `m` | recorded `t` |
|-----:|-------------:|------------------:|---------------|------------:|-------------:|-------------:|-------------:|
| 0 | baseline | none | no firing | 0 | 5 | 0 | 12 |
| 1 | 5 | 1 | no | 0 | 4 | 1 | 12 |
| 2 | 4 | 1 | no | 0 | 3 | 2 | 12 |
| 3 | 3 | 1 | no | 0 | 2 | 3 | 12 |
| 4 | 2 | 1 | no | 0 | 1 | 4 | 12 |
| 5 | 1 | 1 | no | 0 | 0 | 5 | 12 |
| 6 | 0 | 0 | yes | 2 | 0 | 5 | 10 |
| 7 | 0 | 0 | yes | 2 | 0 | 5 | 8 |
| 8 | 0 | 0 | yes | 2 | 0 | 5 | 6 |

`r` series = **`[5, 4, 3, 2, 1, 0, 0, 0, 0]`**; `m` series =
**`[0, 1, 2, 3, 4, 5, 5, 5, 5]`**; `t` series =
**`[12, 12, 12, 12, 12, 12, 10, 8, 6]`**.

### Worked instance — label modifier engine of growth

Source `src` pushes through resource connection `grow` into pool `p`. `grow`
starts with fixed label `1`. State connection `fb` is a label modifier
`p -> grow` with label `+1`; it updates `grow`'s evolving rate from `p`'s
per-step change. `run.steps = 6`.

| step | rate used by `grow` | `p` snapshot | resource-committed `p` | `deltaS` | next rate | recorded `p` |
|-----:|---------------------:|-------------:|-----------------------:|---------:|----------:|-------------:|
| 0 | baseline | 0 | 0 | none | 1 | 0 |
| 1 | 1 | 0 | 1 | 1 | 2 | 1 |
| 2 | 2 | 1 | 3 | 2 | 4 | 3 |
| 3 | 4 | 3 | 7 | 4 | 8 | 7 |
| 4 | 8 | 7 | 15 | 8 | 16 | 15 |
| 5 | 16 | 15 | 31 | 16 | 32 | 31 |
| 6 | 32 | 31 | 63 | 32 | 64 | 63 |

`p` series = **`[0, 1, 3, 7, 15, 31, 63]`**.

### Worked instance — anchored fractional node modifiers

Source `feed` pushes `1` per step into origin pool `o`, which starts at `7`.
State modifier `m_dec` is `o -> dec` with label `-2/4`; state modifier
`m_same` is `o -> same` with label `+1/3`. The authoritative fractional anchors
are raw, unreduced triples: for `deltaS = 1`, `-2/4` applies `-2`, while `+1/3`
applies `0`; for `deltaS = 0`, any fractional modifier applies `0`.

| step | `o` snapshot | resource-committed `o` | `deltaS` | `dec` modifier | `same` modifier | recorded `o` | recorded `dec` | recorded `same` |
|-----:|-------------:|-----------------------:|---------:|---------------:|----------------:|-------------:|---------------:|----------------:|
| 0 | baseline | 7 | none | none | none | 7 | 8 | 5 |
| 1 | 7 | 8 | 1 | -2 | 0 | 8 | 6 | 5 |
| 2 | 8 | 9 | 1 | -2 | 0 | 9 | 4 | 5 |
| 3 | 9 | 10 | 1 | -2 | 0 | 10 | 2 | 5 |
| 4 | 10 | 11 | 1 | -2 | 0 | 11 | 0 | 5 |

`o` series = **`[7, 8, 9, 10, 11]`**; `dec` series =
**`[8, 6, 4, 2, 0]`**; `same` series = **`[5, 5, 5, 5, 5]`**.

### Worked instance — passive register drives an end condition

Source `sp` pushes `1` per step into pool `p`, which starts at `0`. Pool `q`
starts at `5` and automatic drain `dq` pulls `1` per step from it. Passive
register `reg` has formula `a>3 and b==0`; input `a` is bound by `p -> reg`,
and input `b` is bound by `q -> reg`. End condition `done` reads `reg >= 1`.
`run.steps = 6`.

The register is evaluated at step 2 from the start-of-step snapshot before any
same-step source fill or drain pull. Its value is fixed for the whole step and
is not recomputed after commit. The predicate first becomes true for the
committed pool state after step 5 (`p=5`, `q=0`), so the register and the end
condition react on step 6. The end condition therefore fires at step 6, not step
5.

| step | start `p` | start `q` | register eval `a>3 and b==0` | staged resource flow | recorded `p` | recorded `q` | recorded `reg` | end-condition check |
|-----:|----------:|----------:|-------------------------------|----------------------|-------------:|-------------:|---------------:|---------------------|
| 0 | 0 | 5 | baseline: false | no firing | 0 | 5 | 0 | no check |
| 1 | 0 | 5 | false | `sp` fills 1, `dq` drains 1 | 1 | 4 | 0 | false |
| 2 | 1 | 4 | false | `sp` fills 1, `dq` drains 1 | 2 | 3 | 0 | false |
| 3 | 2 | 3 | false | `sp` fills 1, `dq` drains 1 | 3 | 2 | 0 | false |
| 4 | 3 | 2 | false | `sp` fills 1, `dq` drains 1 | 4 | 1 | 0 | false |
| 5 | 4 | 1 | false (`b != 0`) | `sp` fills 1, `dq` drains 1 | 5 | 0 | 0 | false |
| 6 | 5 | 0 | true | `sp` fills 1, `dq` drains 0 | 6 | 0 | 1 | `done` true |

`p` series = **`[0, 1, 2, 3, 4, 5, 6]`**; `q` series =
**`[5, 4, 3, 2, 1, 0, 0]`**; `reg` series =
**`[0, 0, 0, 0, 0, 0, 1]`**; adapter output includes
**`"endConditionId": "done"`**.

**Determinism.** M1 includes dice labels, so `run.seed` is behaviorally
significant. A conforming adapter must produce byte-identical dice streams from
the same seed using the PRNG, die roll, and draw order pinned in §4. The
conformance diff is **exact** for quick series, batch matrices, and batch
`min`/`max`/`sum` statistics; batch `mean`/`median`/`std` statistics use the
absolute tolerance defined in §4.1.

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

### Worked instance — converter chain

A source pushes `2` raw units per step into pool `raw`. Converter `conv` consumes
`q = 3` raw units per conversion and produces `p = 1` product unit to pool
`product`. `run.steps = 6`.

The connection order is bytewise by origin id then connection id, so
`conv → product` sorts before `raw → conv` because `"conv" < "raw"`. Converter
produce is still staged from the same-step pull/convert unit keyed on `conv`, not
from whichever converter connection is visited first.

| step | raw snapshot | pulled | buffer before → after commit | product produced | raw value | product value |
|-----:|-------------:|-------:|------------------------------:|-----------------:|----------:|--------------:|
| 0 | 0 | baseline | 0 | baseline | 0 | 0 |
| 1 | 0 | 0 | 0 → 0 | 0 | 2 | 0 |
| 2 | 2 | 2 | 0 → 2 | 0 | 2 | 0 |
| 3 | 2 | 2 | 2 → 1 | 1 | 2 | 1 |
| 4 | 2 | 2 | 1 → 0 | 1 | 2 | 2 |
| 5 | 2 | 2 | 0 → 2 | 0 | 2 | 2 |
| 6 | 2 | 2 | 2 → 1 | 1 | 2 | 3 |

`raw` series = **`[0, 2, 2, 2, 2, 2, 2]`**; `product` series =
**`[0, 0, 0, 1, 2, 2, 3]`**. When `q = 0`, the converter pulls `0`, performs `0`
conversions, and does not divide by zero. When `p = 0`, conversions may consume
buffer but stage no product.

### Worked instance — delay parallel pipeline

Pool `inbox` starts with `5` units. Automatic delay `dly` admits `1` unit per
step from `inbox`; its output label is `3`, so each admitted unit is held for
three steps and released to `outbox` at commit of step `t + 3`. `run.steps = 8`.

| step | inbox snapshot | admitted | released | delay in-process | inbox value | outbox value |
|-----:|---------------:|---------:|---------:|-----------------:|------------:|-------------:|
| 0 | 5 | baseline | baseline | 0 | 5 | 0 |
| 1 | 5 | 1 | 0 | 1 | 4 | 0 |
| 2 | 4 | 1 | 0 | 2 | 3 | 0 |
| 3 | 3 | 1 | 0 | 3 | 2 | 0 |
| 4 | 2 | 1 | 1 | 3 | 1 | 1 |
| 5 | 1 | 1 | 1 | 3 | 0 | 2 |
| 6 | 0 | 0 | 1 | 2 | 0 | 3 |
| 7 | 0 | 0 | 1 | 1 | 0 | 4 |
| 8 | 0 | 0 | 1 | 0 | 0 | 5 |

`inbox` series = **`[5, 4, 3, 2, 1, 0, 0, 0, 0]`**; `dly` series =
**`[0, 1, 2, 3, 3, 3, 2, 1, 0]`**; `outbox` series =
**`[0, 0, 0, 0, 1, 2, 3, 4, 5]`**. The first unit admitted at step 1 first
appears in `outbox` at recorded step 4; the last unit admitted at step 5 first
appears at recorded step 8.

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
| `connections` | yes | array of **Resource connection** or **State connection** objects | All connections. |
| `id` | no | string | Diagram id; ignored by the M1 step semantic if present. |
| `name` | no | string | Human diagram name; ignored by the step semantic. |
| `defaultDie` | no | integer, minimum `1` | Diagram-level default faces used by bare dice labels such as `"D"` and `"2D"`. Required by `validate` when a dice label omits explicit faces. |

**Version decision for additive node/connection additions.** Drain nodes,
pool-to-drain resource connections, the `"all"` flow-rate label, capacity
fields, pool-to-pool pulls, dice labels, Multiple Run fixtures, converter nodes,
delay nodes,
endCondition nodes, state end-condition activators, state activators that gate
source/drain firing, triggers, modifiers, and passive register nodes are
additive to the original source-to-pool contract: existing version-1 diagrams
continue to validate and keep the same meaning.
Schema, fixture, and adapter work therefore updates the version-1 contract rather
than introducing parallel version-2 artifacts, and the schema continues to use
`const: 1`. A future change must bump the version only when an existing valid
diagram would be reinterpreted, rejected, or require migration.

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
| `type` | yes | `"pool"` \| `"source"` \| `"drain"` \| `"converter"` \| `"delay"` \| `"endCondition"` \| `"register"` | The only seven node types in M1. |
| `label` | no | string | Display name (human-facing; not the flow-rate label). |
| `activationMode` | source/drain/converter/delay: yes; pool/register/endCondition: no | source/converter/delay: `"automatic"`; drain: `"automatic"` \| `"passive"` | How a node is marked for firing. Passive is valid only on drains. Meaningful only on `source`, `drain`, `converter`, and `delay`; a `pool` omits it. |
| `mode` | register: yes; others: no | register: `"passive"` | Passive register mode. Interactive registers are out of scope. |
| `formula` | register: yes; others: no | string | Passive register formula. M1 validates the conjunction-of-comparisons grammar described in §2. |
| `showInChart` | no | boolean | Chart-recording flag (from `08`). **Schema-owned field.** When omitted it defaults to `false` (not charted). `true` is permitted on `pool`, `delay`, and `register` nodes in M1. A `source`, `drain`, `converter`, or `endCondition` carries no value series, so `showInChart: true` on those nodes is rejected. |

### Pool (additional field)

| Field | Required | M1 type / values | Meaning |
|-------|:--------:|------------------|---------|
| `resources` | yes | object `{ "default": <non-negative integer> }` | Initial held counts, keyed by color id. M1 has exactly one implicit color, id **`"default"`** (e.g. `{ "default": 0 }`). The object is **closed**: `"default"` is the only permitted key (`additionalProperties: false`) and it is required. The pool's value is the **sum** of these counts. Keyed-by-color shape matches `10`; later color milestones add keys instead of changing the field's type. |
| `capacity` | no | non-negative integer | Optional maximum total held by the pool. Omitted means unlimited capacity. Initial `resources["default"]` must not exceed capacity. |
| `overflowAction` | no | `"block"` \| `"drain"` | Requires `capacity`. When `capacity` is present and `overflowAction` is omitted, the default action is **`"block"`**. `"block"` refuses excess; `"drain"` destroys excess pulled from a pool origin. |

### Drain (additional constraints)

A `drain` has no `resources` field and never holds resources between steps. It
must not be charted in M1: `showInChart` may be omitted or explicitly `false`,
but `showInChart: true` is rejected. An automatic drain pulls resources from a
pool through an incoming `resource` connection and destroys them during the
automatic staging pass. A passive drain never fires automatically and may be
fired only by one trigger state connection.

### Converter (additional constraints)

A `converter` has no `resources` or `capacity` fields. It carries an internal
single-color integer buffer that starts at `0` at the start of every run and is
not charted. `showInChart` may be omitted or explicitly `false`, but
`showInChart: true` is rejected. This increment admits exactly one inbound
`pool → converter` resource connection and exactly one outbound
`converter → pool` resource connection. Multiple inputs/outputs, converter
charting, source/drain endpoints on converters, converter-to-converter
connections, and `"all"` on either converter connection are out of scope.

### Delay (additional constraints)

A `delay` has no `resources` or `capacity` fields. It carries a run-local
per-cohort integer buffer that starts empty at the start of every run.
`activationMode` is required and fixed to `"automatic"` in this increment.
`showInChart: true` is permitted and records the delay's in-process count after
each committed step. This increment admits exactly one inbound `pool → delay`
resource connection and exactly one outbound `delay → pool` resource connection.
The input connection label must be a fixed non-negative integer admit rate; the
output connection label must be a fixed positive integer steps value. `"all"`,
dice labels, random delay durations, dynamic delay durations, delay state
origins, delay activators, and label modifiers targeting delay input/output
connections are out of scope.

### End Condition (additional constraints)

An `endCondition` has no `resources`, `capacity`, or `activationMode` fields and
is not charted. It accepts exactly one inbound `state` connection from a pool or
register; that connection's label is the activator condition. An endCondition has
no resource endpoints and no outbound connections. The engine checks all
endConditions after each committed and recorded step; the first satisfying step
halts the quick run and reports the firing node id in `endConditionId`.

### Register (M1 subset)

A `register` has `mode: "passive"` and a `formula`. It has no `resources`,
`capacity`, or `activationMode` fields. Its inputs are state connections from
pools to the register. Each input label is a distinct single lowercase letter
(`[a-z]`) that binds the origin pool's start-of-step snapshot value to the same
variable name in `formula`. Every variable referenced by `formula` must have a
matching input letter, and every declared input letter must be referenced by the
formula.

A passive register's output is a state connection from the register to a
`source`, automatic `drain`, or `endCondition`, carrying a condition label. The
condition reads the register's numeric value: `1` for formula true, `0` for
formula false in this M1 slice. Register inputs are pools only; register-to-
register dependencies and interactive registers are out of scope.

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
| `originId` | yes | string | Must reference either a **`source`** for source-to-pool flow, a **`pool`** for pull flow, a **`converter`** for converter output, or a **`delay`** for delay output. |
| `targetId` | yes | string | Must reference either a **`pool`** for source-to-pool, pool-to-pool, converter-to-pool, or delay-to-pool flow; a **`drain`** for pool-to-drain flow; a **`converter`** for pool-to-converter flow; or a **`delay`** for pool-to-delay flow. |
| `label` | yes | string matching the broad M1 label pattern (see below) | The flow rate, encoded as a **JSON string**. |

The seven valid M1 resource-connection endpoint pairs are **source-to-pool**,
**pool-to-drain**, **pool-to-pool**, **pool-to-converter**,
**converter-to-pool**, **pool-to-delay**, and **delay-to-pool**. A resource
connection whose `originId` equals `targetId`
is a rejected self-loop. The valid endpoint/label combinations are:

- **source-to-pool:** `label` must be a non-negative integer string matching
  `^(0|[1-9][0-9]*)$` or a dice form; `"all"` is invalid on source output
  because a source has unlimited supply.
- **pool-to-drain** and **pool-to-pool:** `label` may be either a non-negative
  integer string matching `^(0|[1-9][0-9]*)$`, the literal string `"all"`, or a
  dice form.
- **pool-to-converter** and **converter-to-pool:** `label` must be a
  non-negative integer string matching `^(0|[1-9][0-9]*)$` or a dice form;
  `"all"` is invalid on converter connections.
- **pool-to-delay:** `label` must be a fixed non-negative integer string
  matching `^(0|[1-9][0-9]*)$`; `"all"` and dice labels are invalid.
- **delay-to-pool:** `label` must be a fixed positive integer string matching
  `^([1-9][0-9]*)$`; this is the delay duration in steps, not a flow rate.
  `"all"`, dice labels, and `"0"` are invalid.

For schema implementation, the copy-pasteable broad M1 label pattern is
`^(0|[1-9][0-9]*|all|([1-9][0-9]*)?D([1-9][0-9]*)?)$`. JSON Schema owns the
closed object shapes, node type enum, connection kind, and broad label syntax.
`validate.rs` owns the value-based checks that require resolved ids: node ids
and connection ids must be unique, ids must exist, referenced node types must
match one of the valid endpoint pairs, self-loops are rejected, `"all"` must be
rejected unless the resolved endpoint pair is a drain or pool-to-pool pull, bare
dice labels with no explicit faces require top-level `defaultDie`, each pool may
have **at most one** outbound pull resource connection (pool-to-drain,
pool-to-pool, pool-to-converter, or pool-to-delay), each capacity pool may have
**at most one** inbound resource connection, each converter must have exactly one
inbound pool-to-converter connection and exactly one outbound converter-to-pool
connection, each delay must have exactly one inbound pool-to-delay connection
and exactly one outbound delay-to-pool connection, and initial resources must not
exceed declared capacity.

### State connection (M1 subset)

| Field | Required | M1 type / values | Meaning |
|-------|:--------:|------------------|---------|
| `id` | yes | string | Unique connection id. |
| `kind` | yes | `"state"` | State connections move no resources. |
| `originId` | yes | string | Must reference a **`pool`** for register inputs, triggers, and modifiers; or a **`pool`** or **`register`** for activators. |
| `targetId` | yes | string | Must reference a **`source`**, automatic **`drain`**, or **`endCondition`** node for an activator; a passive **`drain`** for a trigger; a **`register`** for a register-input binding; a **`pool`** node for a node modifier; or a **resource connection id** for a label modifier. |
| `label` | yes | condition, trigger, modifier, or register-input string | Activator condition over the origin pool/register value, trigger label `*`/`!`, signed modifier magnitude, or register input binding letter. |

The valid M1 state endpoint pairs are **pool-to-source activator**,
**pool-to-automatic-drain activator**, **pool-to-passive-drain trigger**,
**pool-to-endCondition**, **pool-to-register input binding**,
**register-to-source activator**, **register-to-automatic-drain activator**,
**register-to-endCondition activator**, **pool-to-pool node modifier**, and
**pool-to-resource-connection label modifier**. State connections targeting
sources or automatic drains gate ordinary automatic firing against the origin
pool's start-of-step snapshot or the origin register's step-2 value. Multiple
activators into the same source or automatic drain are conjunctive: all must pass
for the node to fire that step. State connections targeting endConditions are
checked separately after recording against the origin pool's committed value or
the origin register's fixed step value and may terminate a quick run. State
connections targeting registers are input bindings. State connections targeting
passive drains are triggers. State connections targeting pools modify that
pool's value from the origin pool's `deltaS`; state connections targeting
resource connection ids modify that connection's evolving fixed rate for the next
step.

The copy-pasteable condition label pattern is
`^(==|!=|>=|<=|>|<|=)?(0|[1-9][0-9]*)$`. A bare number and `=N` both mean
`==N`. Thresholds are non-negative integers with no leading zeros.

The copy-pasteable modifier label pattern is
`^[+-]((0|[1-9][0-9]*)(/[1-9][0-9]*)?)?$`. Bare `+` and `-` mean `+1` and `-1`.
Integer modifier labels are valid for node and label modifiers. Fractional
modifier labels are valid only for node modifiers, with the anchored fractional
application documented in `docs/DEVIATIONS.md`.

The copy-pasteable register-input label pattern is `^[a-z]$`. A single
lowercase letter does not match the condition, trigger, or modifier patterns
above, so it is a distinct label form. Endpoint-sensitive validation requires
this label form to appear only on pool-to-register state connections.

### Trigger (M1 subset)

The copy-pasteable trigger label pattern is `^[*!]$`. Trigger labels do not
overlap condition labels
`^(==|!=|>=|<=|>|<|=)?(0|[1-9][0-9]*)$` or modifier labels
`^[+-]((0|[1-9][0-9]*)(/[1-9][0-9]*)?)?$`.

A trigger state connection is **pool-to-passive-drain** with label `*` or `!`.
The origin pool must have exactly one inbound fixed-integer pull connection. The
target drain must have `activationMode: "passive"` and exactly one inbound
pool-to-drain resource connection. A passive drain must be the target of exactly
one trigger. Activators target only automatic drains; triggers target only
passive drains.

When a diagram contains any modifier state connection, node ids and connection
ids must be disjoint. A modifier `targetId` resolves to a resource connection id
only when no node has that id; this keeps label-modifier and node-modifier
classification identical across implementations.

### M1 topology cardinality

M1 accepts the following topology family:

- one or more `source` nodes;
- one or more `pool` nodes;
- zero or more `drain` nodes;
- zero or more `converter` nodes;
- zero or more `delay` nodes;
- zero or more `endCondition` nodes;
- zero or more passive `register` nodes;
- every `resource` connection is source-to-pool, pool-to-drain, pool-to-pool,
  pool-to-converter, converter-to-pool, pool-to-delay, or delay-to-pool;
- every `state` connection is pool-to-source activator, pool-to-automatic-drain
  activator, pool-to-passive-drain trigger, pool-to-endCondition,
  pool-to-register input binding, register-to-source activator,
  register-to-automatic-drain activator, register-to-endCondition activator,
  pool-to-pool node modifier, or pool-to-resource-connection label modifier;
- every `source` has at least one outbound source-to-pool connection, no inbound
  resource connections, and zero or more inbound state activators;
- every automatic `drain` has at least one inbound pool-to-drain connection, no
  outbound resource connections, and zero or more inbound state activators;
- every passive `drain` has exactly one inbound pool-to-drain connection, exactly
  one inbound trigger state connection, no inbound activators, and no outbound
  resource connections;
- every `converter` has exactly one inbound pool-to-converter connection and
  exactly one outbound converter-to-pool connection;
- every `delay` has exactly one inbound pool-to-delay connection and exactly one
  outbound delay-to-pool connection;
- every `endCondition` has exactly one inbound state activator and no other
  connections;
- every `register` has one inbound pool-to-register state connection per
  declared formula variable, each labelled by a distinct input letter, and at
  least one outbound condition activator to a source, automatic drain, or
  endCondition;
- every `pool` may have any number of inbound source-to-pool, pool-to-pool,
  converter-to-pool, or delay-to-pool connections unless it declares capacity;
- every pool with `capacity` may have at most one inbound resource connection;
- every `pool` may have at most one outbound pull connection;
- every trigger origin pool has exactly one inbound fixed-integer pool-to-pool
  pull connection.

The canonical tap-and-bucket fixture is the smallest no-drain member of this
family. The canonical bathtub fixture is the smallest drain member: one source,
one pool, one drain, one source-to-pool connection, and one pool-to-drain
connection. `validate.rs` owns these cardinality and reachability checks because
JSON Schema cannot prove them by id reference.

**The flow-rate `label` is a JSON string, not a JSON number.** It is either the
literal `"all"`, a non-negative integer string matching `^(0|[1-9][0-9]*)$`, or
a dice form matching `([1-9][0-9]*)?D([1-9][0-9]*)?` (no leading zeros; no sign;
no fraction). Implementors parse an integer label to obtain the fixed rate `r`;
`"all"` means the full start-of-step snapshot available at the origin pool and
is valid only for pool-to-drain and pool-to-pool pull connections. Dice labels
are valid on supported non-delay endpoint pairs. Delay input/output labels are
fixed integers only, and delay output steps must be positive. Source-to-pool
`"all"` is invalid. This deliberately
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

## 4. Deterministic dice contract

The run PRNG is **SplitMix64**, seeded with `state = run.seed`. There is one
generator per run and it is consumed only by random labels. `next_u64()` is:

1. `state = state.wrapping_add(0x9E3779B97F4A7C15)`
2. `z = state`
3. `z = (z ^ (z >> 30)).wrapping_mul(0xBF58476D1CE4E5B9)`
4. `z = (z ^ (z >> 27)).wrapping_mul(0x94D049BB133111EB)`
5. return `z ^ (z >> 31)`

The seed-0 known-answer vector is:

```text
e220a8397b1dcdaf, 6e789e6aa1b965f4, 06c45d188009454f, f88bb8a8724c81ec
```

An unbiased die roll `roll(rng, faces)` returns an integer in `1..=faces` by
modulo rejection:

1. `n = faces`
2. `rem = 2^64 mod n`, equivalently `((u64::MAX % n) + 1) % n`
3. draw `x = next_u64()`
4. accept when `x <= u64::MAX - rem`, returning `(x % n) + 1`
5. otherwise redraw

Dice label forms:

- `"Dx"` rolls one `x`-faced die.
- `"yDx"` rolls `y` dice left-to-right and sums them.
- `"D"` and `"yD"` use top-level `defaultDie` as the face count.

Known-answer roll vectors for `seed: 0`:

| Label | Rolls |
|-------|-------|
| `D6` | `[2, 1, 2, 5, 2, 1, 6, 3]` |
| `D20` | `[16, 1, 20, 5, 8, 11, 14, 1]` |
| `2D6` | `[3, 7, 3, 9, 9, 7]` |

Within each executed step, random labels draw in ascending origin `node.id`,
then ascending `connection.id`, with both ids compared bytewise/
lexicographically. This is one global order across endpoint categories: source
pushes, drain pulls, and pool-to-pool pulls are not grouped separately for
random draw purposes. A single label consumes its draws left-to-right (`2D6`
draws twice). Fixed integer labels and `"all"` labels draw nothing. An
activator-inhibited source or drain skips its resource connections before label
evaluation, so dice labels on inhibited connections consume no PRNG; the global
draw order is the order of connections that actually fire.

### Worked instance — `D6` source

Seed `0`, source label `D6`, pool starts at `0`, and `run.steps = 5`:

| step | roll | pool value |
|-----:|-----:|-----------:|
| 0 | baseline | 0 |
| 1 | 2 | 2 |
| 2 | 1 | 3 |
| 3 | 2 | 5 |
| 4 | 5 | 10 |
| 5 | 2 | 12 |

Pool series = **`[0, 2, 3, 5, 10, 12]`**.

### Worked instance — `2D6` source

Seed `0`, source label `2D6`, pool starts at `0`, and `run.steps = 4`:

| step | rolls | sum | pool value |
|-----:|-------|----:|-----------:|
| 0 | baseline | 0 | 0 |
| 1 | 2, 1 | 3 | 3 |
| 2 | 2, 5 | 7 | 10 |
| 3 | 2, 1 | 3 | 13 |
| 4 | 6, 3 | 9 | 22 |

Pool series = **`[0, 3, 10, 13, 22]`**.

### Worked instance — draw order across categories

Seed `0`, pool starts at `10`, drain pull `c1: "D6"` originates at node
`"pool"`, and source push `c2: "D6"` originates at node `"src"`. Because
`"pool"` sorts before `"src"`, the drain draws before the source each step:

| step | drain roll | source roll | pool value |
|-----:|-----------:|------------:|-----------:|
| 0 | baseline | baseline | 10 |
| 1 | 2 | 1 | 9 |
| 2 | 2 | 5 | 12 |

Pool series = **`[10, 9, 12]`**.

---

## 4.1. Multiple Run batch contract

Multiple Run is a fixture/conformance-runner mode above the frozen adapter
boundary in §5. It does not add a batch mode to an engine adapter. A Multiple Run
fixture derives per-iteration seeds from one base seed, then runs the existing
single quick adapter once per derived seed.

### Per-iteration seed derivation

Given `base_seed = run.seed` and `iterations = N`, construct one SplitMix64 seed
generator with `state = base_seed`, using the exact algorithm in §4. For
iteration `i = 0..N-1`, take:

```text
seed_i = seed_gen.next_u64()
```

Iteration `i` is then an ordinary single quick run with:

```json
{ "mode": "quick", "seed": seed_i, "steps": run.steps }
```

Dice draws inside that quick run consume `seed_i` exactly as §4 defines. Fixed
integer labels and `"all"` labels draw no dice. Therefore fixed-rate / `"all"`-
only diagrams produce identical rows for every iteration and are independent of
both the base seed and the derived seeds.

For `base_seed = 0`, the first four per-iteration seeds are the §4 seed-0
known-answer vector:

```text
seed_0 = 0xe220a8397b1dcdaf
seed_1 = 0x6e789e6aa1b965f4
seed_2 = 0x06c45d188009454f
seed_3 = 0xf88bb8a8724c81ec
```

### Batch matrix

For each `showInChart` node, the batch matrix is an ordered list of `N`
per-iteration series. Row `i` is iteration `i`'s single-run series, and every row
has `run.steps + 1` entries per §1. Matrix values are integers, so they are
exactly reproducible and language-agnostic.

### Per-step statistics

For a charted node and step index `t in 0..=run.steps`, define:

```text
xs = [matrix[node][i][t] for i in 0..N-1]
```

The statistics are:

- `min(xs)`, `max(xs)`, and `sum(xs)` as integers. These are part of the exact
  cross-language conformance diff.
- `mean = sum(xs) / N`.
- `median` is the middle element after sorting `xs` when `N` is odd; when `N` is
  even, it is the arithmetic mean of the two middle elements.
- `std` is population standard deviation: `sqrt(sum((x - mean)^2) / N)`.

All six arrays are carried in Multiple Run fixtures and are part of the
conformance diff. `min`, `max`, and `sum` remain exact integer comparisons.
`mean`, `median`, and `std` are f64 presentational stats and are compared with a
single absolute tolerance:

```text
|actual - expected| <= 1e-9
```

This tolerance applies only to `mean`/`median`/`std`. M1 pool counts in fixtures
are small (fixture stats are currently <= 16), so an absolute tolerance is
sufficient. A future large-count milestone may need combined absolute and
relative tolerance because floating-point error scales with magnitude; that is
out of scope for M1.

### Worked Multiple Run instance

The fixed-rate golden `fixtures/monte-carlo-fixed-rate.json` has a source label
`"2"`, pool start `0`, `steps = 3`, `iterations = 4`, and `base_seed = 0`.
Because the label is fixed, no dice are drawn and every row is identical:

| node | matrix |
|------|--------|
| `pool` | `[[0, 2, 4, 6], [0, 2, 4, 6], [0, 2, 4, 6], [0, 2, 4, 6]]` |

Per-step stats:

| step | values | min | max | sum | mean | median | std |
|-----:|--------|----:|----:|----:|-----:|-------:|----:|
| 0 | `[0, 0, 0, 0]` | 0 | 0 | 0 | 0 | 0 | 0 |
| 1 | `[2, 2, 2, 2]` | 2 | 2 | 8 | 2 | 2 | 0 |
| 2 | `[4, 4, 4, 4]` | 4 | 4 | 16 | 4 | 4 | 0 |
| 3 | `[6, 6, 6, 6]` | 6 | 6 | 24 | 6 | 6 | 0 |

---

## 5. Engine-adapter JSON contract (frozen)

The conformance runner checks an engine by driving an **adapter**: a subprocess
that reads JSON on stdin and writes JSON on stdout, so an engine in **any**
language can be tested. An in-process Rust trait mirrors the same shapes. This
boundary is **frozen now** — downstream repos depend on it.

### Input — adapter stdin

Exactly a diagram and a **quick** run block:

```json
{
  "diagram": { "...": "the fixture's diagram object" },
  "run": { "mode": "quick", "seed": 0, "steps": 5 }
}
```

- `run.mode` is the string `"quick"` (headless single deterministic play); it is
  the only legal value at the adapter boundary.
- `run.seed` is a non-negative integer; `run.steps` is a non-negative integer
  (`= N`, the number of executed steps). Both are required.
- The adapter **never** receives `expect`. A green `conform` must be a real
  computation, not an echo of the expected answer.
- A fixture with `run.mode == "multiple"` is driven above this boundary: the
  conformance runner derives seeds per §4.1 and calls the adapter once per
  iteration with `mode:"quick"`.

### Output — adapter stdout

An object containing quick series and, only when termination occurs, the firing
end-condition id:

```json
{
  "series": { "<nodeId>": [0, 1, 2, 3, 4, 5] },
  "endConditionId": "ecA"
}
```

- `series` is keyed by **exactly** the diagram's `showInChart` nodes — no more,
  no less. Pools, delays, and passive registers may appear when charted; a
  `source`, `drain`, `converter`, or `endCondition` has no series.
- For an unterminated run, each array carries the **`N + 1`**
  step-0-baseline entries (indices `0..run.steps`), per §1.
- For a run terminated by an end condition at step `k <= N`, each array carries
  **`k + 1`** entries, indices `0..k`; the terminating step is included.
- `endConditionId` is optional and present iff a quick run terminated via an
  endCondition. Absence means the run reached the step limit. This increment
  deliberately does not add an `endedBy` field.

### Diff rule (`conform`)

For quick fixtures, `conform` compares the adapter's `series` against the
fixture's `expect.series` and compares adapter `endConditionId` against
`expect.endConditionId`:

- **Key-set-strict:** the adapter's series key-set must **equal** `expect.series`'s
  key-set. Any extra or missing `nodeId` is a conformance failure.
- **Exact values:** every array must match element-for-element, same length, no
  numeric tolerance.
- **End condition id:** both absent is success; a missing, extra, or different
  `endConditionId` is a conformance failure.

For multiple fixtures, `conform` derives per-iteration seeds, calls this quick
adapter boundary once per iteration, collects the returned `series` into
`expect.batch.series`, computes `min`/`max`/`sum` plus `mean`/`median`/`std`, and
diffs that batch object. The matrix and `min`/`max`/`sum` are exact; the three
float stats use the §4.1 absolute tolerance.

### Determinism restated

For diagrams with random labels, an adapter must return the same `series` for
the same `seed`, PRNG algorithm, roll algorithm, and draw order. For diagrams
with no random labels, fixed labels and `"all"` consume no draws, so the output
is independent of `seed`.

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
`pool`, `drain`, `converter`, `delay`, `endCondition`, and `register`; another
flow-rate label form beyond non-negative integer strings, `"all"`, and dice;
state labels beyond comparisons, triggers, register inputs, and the admitted
signed modifier labels; multi-inbound capacity contention; additional colors;
state connections beyond the endpoint pairs listed in §3; activators that gate
converters, pools, registers, or delays; delay-as-state-connection-origin;
random or dynamically modified delay durations; queue, gate, trader, or color
semantics; interval (`+xi`) or percentage (`+x%`) modifiers; decimal modifiers
such as `-0.3`; modifiers on dice or `"all"` rates; negative-value pool
semantics; modifier chaining; non-pool modifier origins; `endedBy`; or batch
end-condition aggregation, it does **not** belong to M1 — drop it. The surface
grows one small behavior slice at a time, in lockstep with the engine that
implements it, so the conformance suite stays green and meaningful. Changes to
anything pinned in this document require a deliberate edit plus a schema/behavior
changelog entry.
