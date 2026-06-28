# Handoff: modifier-label implementation notes

This note freezes the current `sim-expression` seams before adding modifier
labels. It is based on the current in-repo docs and code:

- No `docs/specs/` or `docs/adr/` directory is present in this checkout.
- Before this note, `docs/handoff/all-flow-rate.md` was the only current
  handoff document in this checkout.
- The relevant implementation and tests are `src/token.rs`, `src/ast.rs`,
  `src/eval.rs`, `src/lib.rs`, `src/error.rs`, `tests/flow_rate.rs`, and
  `tests/condition.rs`.

## Frozen public seams

The existing public API signatures and behavior are frozen for downstream
`sim-engine` consumers:

```rust
pub fn evaluate_flow_rate(
    label: &str,
    env: &impl Environment,
    rng: &mut impl Rng,
) -> Result<FlowRate, LabelError>;

pub fn evaluate_condition(label: &str, value: i64) -> Result<bool, LabelError>;
```

Modifier work must not rename these functions, change their argument lists, or
change their existing accepted/rejected forms. A new modifier API should be
additive, with its own public entry point and result type, instead of widening
`evaluate_flow_rate` or `evaluate_condition` to carry modifier semantics.

The supported downstream surface includes the root re-exports
`evaluate_flow_rate`, `evaluate_condition`, `FlowRate`, `Environment`, `Rng`,
and `LabelError`, plus their existing public module paths:
`sim_expression::eval::{evaluate_flow_rate, evaluate_condition, FlowRate}`,
`sim_expression::env::Environment`, `sim_expression::rng::Rng`, and
`sim_expression::error::LabelError`. Later work must not rename or hide those
paths without a coordinated breaking-change plan.

`Token`, `Expr`, parser helpers, and evaluator helpers are not importable
outside the crate (`pub(crate)` or private) and can grow additively.

## Current pipeline seams

The tokenizer is already context-specific:

- `tokenize` handles flow-rate labels: non-negative integer literals, dice
  forms (`D`, `D6`, `2D`, `2D6`), and exact lowercase `all`.
- `tokenize_condition` handles activator condition labels: comparison operators
  and non-negative integer thresholds.
- Neither tokenizer recognizes state modifiers today.

Modifier work should follow that split by adding modifier-specific tokenization
and parsing rather than overloading flow-rate or condition parsing. Keep
half-parsing out of unrelated contexts: a form that is valid as a modifier must
continue to be invalid when passed to `evaluate_flow_rate` or
`evaluate_condition`.

The AST grows additively. Current variants are fixed-rate, dice, `all`, and
condition comparison. A modifier variant can be added when the modifier parser
and evaluator land, but placeholder variants for unrelated future grammar should
not be introduced.

## Whitespace and leading zeros

Whitespace and empty-label behavior are part of the existing contract:

- `evaluate_flow_rate("")` and whitespace-only flow-rate labels return
  `Ok(FlowRate::Fixed(1))`, without reading `Environment` or drawing from `Rng`.
- `evaluate_condition("")` and whitespace-only condition labels return
  `LabelError::Parse`.
- Tokenizers skip Unicode `White_Space`, not only ASCII whitespace.
- Surrounding whitespace is accepted for flow-rate and condition labels.
- Interior whitespace separates tokens; if it creates multiple flow-rate values
  or malformed condition shapes, the public API returns `LabelError::Parse`.

The new modifier API should define its own empty-label behavior explicitly.
Shared helpers must not change either old-context behavior.

Leading zeros are accepted and normalize through numeric parsing:

- Flow-rate labels such as `00` and `013` evaluate to fixed `0` and `13`.
- Condition thresholds such as `003` compare against threshold `3`.

Modifier grammar should make an explicit matching decision for leading zeros.
If no contrary requirement appears, preserving this numeric-literal behavior is
the least surprising path.

## Error discipline

The current error model is intentionally variant-based:

- `LabelError::Parse` covers malformed syntax, unsupported characters, more than
  one token in a single-form context, signs in current flow-rate/condition
  contexts, and deferred forms that the current tokenizer does not recognize.
- `LabelError::OutOfRange` covers numeric magnitude overflow, dice magnitude
  overflow, zero-sided dice, and bare dice without a configured default die.
- `LabelError::UnsupportedForm` exists but is not produced by current flow-rate
  or condition evaluation.

Later modifier changes must preserve the existing `Parse` versus `OutOfRange`
boundary for `evaluate_flow_rate` and `evaluate_condition`. A syntactically valid
modifier whose numeric component overflows can use `OutOfRange` in the new
modifier API, but the same string in the old APIs should continue to fail as an
old-context parse error unless the old API explicitly recognizes that form.

Error message text is not stable. Tests and downstream code should match error
variants, not strings.

For the new modifier API, decide explicitly whether recognized-but-deferred
modifier shapes should be `Parse` or `UnsupportedForm`, and pin that decision
with variant-level tests.

## Modifier-like forms that old APIs reject today

The current flow-rate and condition APIs reject modifier-like syntax. Later beads
should add characterization tests before implementation and keep these old
contexts unchanged:

- `+`, `-`, `+1`, `-1`, `++1`, `+1x`, `+x%`, `+xi`, and `-0.3` begin with
  characters the existing flow-rate and condition tokenizers do not accept, so
  they should remain `LabelError::Parse` outside the new modifier API.
- Slash/fractional forms such as `1/3`, `+1/3`, and `-2/4` are not recognized by
  current flow-rate or condition tokenizers. They should remain
  `LabelError::Parse` in those old contexts after modifier support lands.
- Existing flow-rate dice and `all` behavior must remain separate from
  modifiers: `D6` is a flow-rate dice label, `all` is a flow-rate `All`, and both
  are malformed condition labels.
- Existing comparison behavior must remain context-separated: `>=3` is a valid
  condition label and a flow-rate parse error.

This is the main compatibility risk for modifier work: once `+`, `-`, `/`, `%`,
or `i` are recognized for modifiers, do not accidentally make those tokens
visible to the flow-rate or condition parsers.

## API and rollout risks

- Add the modifier public surface additively, likely as
  `evaluate_modifier(label: &str) -> Result<Modifier, LabelError>` plus a
  dedicated `Modifier` value type, then re-export it from `src/lib.rs`. Do not
  reuse `FlowRate` or a raw `i64` as the modifier representation unless the
  modifier grammar is explicitly limited to integer-only forms; fractional,
  percentage, decimal, and suffix-bearing forms need a representation chosen for
  modifier semantics.
- Keep deterministic evaluation explicit. Current fixed-rate, `all`, and
  condition forms do not read `Environment` or `Rng`; dice is the only current
  RNG-consuming form. If modifiers do not need injected state or randomness, keep
  their API free of those arguments.
- Preserve `#[non_exhaustive]` growth discipline on public enums so downstream
  matches stay future-compatible.
- Treat `Environment` and `Rng` trait shapes as frozen public API too. Modifier
  support should not add required methods or new supertrait bounds to either
  trait. If a later milestone must grow one of these traits, prefer defaulted
  methods, and keep any generic helper method behind `where Self: Sized` so
  existing implementors and possible `dyn Environment` / `dyn Rng` use remain
  viable.
- Keep `sim-expression` responsible for classifying/evaluating labels only.
  Engine-side application of a modifier to state remains downstream behavior.
- Run `cargo fmt --check`, `cargo test`, and preferably the full documented
  gates after implementation beads: `cargo build`,
  `cargo clippy --all-targets -- -D warnings`, and
  `RUSTDOCFLAGS="-D warnings" cargo doc --no-deps`.
