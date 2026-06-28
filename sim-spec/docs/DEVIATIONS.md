# Deliberate deviations from the repository catalog

This file records intentional departures from the platform repository catalog
(`docs/simulation/repos/index.html`) so they are visible and committable inside
this repo, rather than living only in an out-of-tree document.

## D1 — The conformance runner lives **in** sim-spec

**Catalog framing.** The repository catalog describes `sim-spec` as
"Specification & conformance fixtures" — the behavioral spec documents, the
diagram JSON Schema, and the golden fixtures — and attributes *"the determinism
conformance harness that runs sim-spec fixtures in CI"* to **`sim-engine`**.

**What we actually built.** `sim-spec` also ships a thin conformance **runner**,
the `sim-conform` crate (`crates/sim-conform`), with:

- `validate` — schema + referential + fixture self-consistency checks;
- `conform` — drives an engine adapter and diffs its per-step series against a
  fixture's `expect.series` (exact, key-set-strict);
- a frozen **engine-adapter JSON boundary** (`docs/contract-m1.md` §5); and
- a **built-in reference adapter** that computes the series independently from
  the diagram.

**Why this is deliberate.** The reference adapter makes `conform` runnable
**today, before `sim-engine` exists**. Without it, the golden fixtures could only
be checked for well-formedness (`validate`), never for behavior, until the engine
was written — and there would be no executable target for the engine to aim at.
Shipping the runner and a reference adapter in the foundation repo means:

1. the fixtures are proven self-consistent and behaviorally meaningful from day
   one (a green `conform` is a real check, not a tautology); and
2. `sim-engine` gets a concrete, frozen contract to implement against.

This does **not** make `sim-spec` depend on any engine or service — it remains
schema + data + a thin, dependency-light runner, consistent with the
foundation-never-depends-on-services rule.

### `sim-engine`'s contract implementation milestone

Because the adapter boundary is frozen here, **`sim-engine` consumes
`sim-spec`'s fixtures and implements an adapter that makes them pass.** That is,
`sim-engine` provides an engine adapter (an executable speaking the
`{ diagram, run }` → `{ series }` JSON boundary, or an in-process implementation
of the same shapes) such that:

```
sim-conform conform fixtures/*.json --engine <sim-engine-adapter>
```

exits green. Today that includes the tap-and-bucket fixture and the Drain bathtub
fixtures for growth, equilibrium, saturation/no-negative behavior, and drain-all
snapshot pulls. The determinism conformance harness the catalog assigns to
`sim-engine` is then *this* runner, invoked from `sim-engine`'s CI; `sim-engine`
implements the engine behind it rather than re-deriving the harness.

## Out-of-band follow-up (cannot be committed from this repo)

The repository catalog at `/Users/punk1290/docs/simulation/repos/index.html`
lives **outside this git repository** and so cannot be edited by an automated
iteration here. It must be reconciled **manually / out-of-band** to reflect D1:

- **`sim-spec` entry:** note that, in addition to the schema and fixtures, it now
  contains the thin conformance runner (`sim-conform`: `validate` + `conform`),
  the engine-adapter JSON boundary, and a built-in reference adapter.
- **`sim-engine` entry:** clarify that the conformance harness it "runs … in CI"
  is `sim-spec`'s `conform`; `sim-engine` *consumes* the runner and *implements an
  adapter* against the frozen boundary, rather than owning the harness itself.
  It must vendor `sim-spec/schema/diagram.schema.json` byte-for-byte and implement
  the same source, pool, drain, pool-to-drain, `"all"` label, and bathtub fixture
  semantics.

Until that edit is made, this file is the source of truth for the deviation.

## D2 — Multiple Run exact conformance covers integers, not float stats

**Contract framing.** Multiple Run defines a batch matrix plus per-step
statistics: integer `min`, `max`, and `sum`, and presentational f64 `mean`,
`median`, and population `std` (`docs/contract-m1.md` §4.1).

**What the conformance fixtures carry.** `expect.batch` includes only the integer
matrix and integer `min`/`max`/`sum` stats. The exact cross-language `conform`
diff compares those values only.

**Why this is deliberate.** The matrix and integer stats are exactly
reproducible across languages. The f64 stats are formula-defined, but exact byte
identity is fragile across accumulation order, population-vs-sample mistakes,
and float-width choices under a no-tolerance diff. Engines should test their own
`mean`, `median`, and `std` computations exactly within the implementation; the
shared conformance boundary remains integer-exact.

## D3 — Fractional modifiers are anchored, with a documented fallback

**Spec framing.** The upstream simulation notes admit fractional node modifiers
such as `+1/3` and `-2/4`, but the general arithmetic rule is ambiguous. The
authoritative examples are raw, unreduced anchors: when an origin pool changes
from `7` to `8` (`deltaS = 1`), `-2/4` lowers the target by `2`, while `+1/3`
produces no change. For `deltaS = 0`, every modifier applies `0`.

**What we pin.** `sim-spec` treats those anchors as normative and defines this
concrete executable function for every other fractional case so the reference
adapter and downstream engine can stay identical:

```text
apply(numerator, denominator, deltaS):
  if deltaS == 0: return 0
  if deltaS == 1 and numerator == -2 and denominator == 4: return -2
  if deltaS == 1 and numerator == 1 and denominator == 3: return 0
  return trunc_toward_zero((numerator * deltaS) / denominator)
```

The `(numerator, denominator)` pair is matched exactly as written after parsing
the raw label; it is not reduced first. No `f(numerator, denominator) * deltaS`
rule reproduces both anchors, so fixtures exercise only the anchored
combinations.

**Related modifier deferrals.** Node-modifier results clamp at `0`; the
negative-value pool regime remains deferred. Label modifiers target only
resource connections whose own label is a fixed non-negative integer; dice and
`"all"` rates are deferred. Modifier chaining is rejected so an origin pool's
`deltaS` is its resource-commit change, independent of modifier ordering.
