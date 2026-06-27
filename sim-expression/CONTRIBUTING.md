# Contributing to sim-expression

This crate is the label/expression engine for the simulation platform. It is
built to **grow one grammar form at a time** while keeping a small, stable
public API. Read this before adding a form.

## Growth discipline

1. **One form at a time, in lockstep with `sim-engine`.** Add a grammar form
   only when a milestone actually needs it. Do not pre-build forms "because the
   grammar has them." The current crate ships fixed integer rates and the
   lowercase `all` flow-rate form; everything else is deferred (see the list
   below).

2. **The public API stays stable across additions.** The frozen names —
   `evaluate_flow_rate`, `FlowRate`, `Environment`, `Rng`, and `LabelError` —
   do not change shape as forms are added. Renaming any of them is a breaking
   change that requires coordinating with downstream engine work. A new form is
   an **additive** change underneath that surface:

   - a new token kind in `token.rs` (only when the form is actually being
     implemented — the tokenizer stays grammar-light otherwise);
   - a new `Expr` variant in `ast.rs` (the enum grows; existing variants are not
     renamed);
   - a new arm in the `eval.rs` evaluator;
   - new `LabelError` variants if needed — the enum is `#[non_exhaustive]`, so
     adding variants does not break downstream `match`es.

3. **No speculative scaffolding, no half-parsing.** Until a form is implemented,
   its syntax is *rejected*, not partially recognized. The tokenizer currently
   recognizes only integer literals and exact lowercase `all`, so other deferred
   forms surface as generic `LabelError::Parse`, never a partially-built AST. Do
   not add placeholder tokens, AST variants, or evaluator arms for forms you are
   not implementing in the same change. (`LabelError::UnsupportedForm` exists
   for the *later* milestones that choose to recognize a specific form and
   reject it by name.)

4. **Every form lands with tests.** Cover the new form's valid cases and its
   malformed/edge cases (each must `Err` cleanly — evaluation never panics).
   Keep the gates green (see below).

5. **Determinism is a hard contract.** Evaluation is pure and deterministic.
   Randomness-bearing forms (dice, probabilities) must draw only from the
   injected `Rng` and honor the engine's fixed seeded-PRNG draw order
   (documented on the `Rng` trait), so the PRNG stream is identical across
   conforming engines.

## Architecture

```text
label string  ──tokenizer──▶  tokens  ──parser──▶  AST  ──evaluator──▶  flow rate
              (token.rs)              (eval.rs)   (ast.rs)  (eval.rs)
```

The pipeline internals are non-public: `Token` and `Expr` are `pub(crate)`
types, and `parse`/`eval` are module-private functions. The only public surface
is the frozen names re-exported at the crate root (see the "Public API" section
of `README.md`). The public value type is `FlowRate`: existing fixed-rate
labels return `FlowRate::Fixed(i64)`, and broader resource-flow forms are added
as variants without changing `evaluate_flow_rate` again.

Cross-repo rollout is ordered: land the `sim-expression` `FlowRate` contract
first, then update `sim-engine/src/flow.rs` to consume `FlowRate::Fixed(i64)`
and `FlowRate::All`. `sim-expression` only classifies `All`; `sim-engine`
resolves it against origin pool availability.

## Deferred grammar forms (future milestones)

These are defined in the platform's shared label-grammar design spec
(`05-labels-and-expressions.md` in the upstream `simulation` design docs — the
same document the in-repo `docs/prompts/` bootstrap prompt builds against) and
are **not** implemented yet. Each is added in a later milestone, one at a time,
in the order `sim-engine` needs it.

Resource-connection (flow-rate) forms:

- **Dice** — `Dx`, `yDx` (e.g. `D6`, `2D5`), combining with `+`/`-`. Bare `D`
  resolves to the diagram default die (`Environment::default_die`). First
  randomness-bearing form — exercises the `Rng` draw order.
- **Probability rate** — `x%` (e.g. `20%`): Bernoulli, move `1` with probability
  `x%`.
- **Interval** — `x|y` (e.g. `1|4`, `D6|3`): move `x` once every `y` steps;
  carries per-connection countdown state.
- **Multiplier** — `x*y` (e.g. `3*D3`): repeat a draw `x` times and sum.
- **Description prefix** — `description: label` (e.g. `damage: D3`): the part
  after `:` is the actual rate.

State-connection forms (modifiers, conditions, triggers):

- **Modifiers** — bare `+`/`-`, `+x`, `-x`, `+x%`, interval (`+xi`) and
  fractional (`+a/b`) modifiers.
- **Conditions** — `==x`, `!=x`, `>=x`, `<=x`, `>x`, `<x`, `=x`, bare `x`
  (equality).
- **Ranges** — `x..y` (also `x-y`).
- **Triggers** — `*` (trigger) and `!` (reverse trigger).

Expression language:

- **Math function library** — arithmetic/comparison/logical operators and the
  function categories (powers, roots, logs, rounding, aggregates, trig, etc.).
  Introduces non-integer intermediate values (truncated to integer only at the
  point of use).
- **Register formulas** — full expressions over single-letter input variables
  (`a`, `b`, `c`, …) bound via `Environment`.

## Shared label-conformance fixtures (future)

Once forms beyond the fixed rate exist, the intent is a **shared
label-conformance fixture set** — `label string → expected value` cases —
co-developed with the `sim-spec` repository, so that `sim-expression` and any
other conforming evaluator are checked against the same golden corpus (mirroring
how `sim-spec` already conformance-tests diagram behavior). No shared fixture
corpus has landed yet; the crate's own unit and integration tests stand in
until the shared corpus exists.

## Quality gates

Every change must keep these green; CI (`sim-expression-ci.yml`, under the
monorepo-root `.github/workflows/`) enforces them on push and PR:

```sh
cargo build
cargo test
cargo fmt --check
cargo clippy --all-targets -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --no-deps
```
