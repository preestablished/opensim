# Handoff: source and drain activators for `sim-engine`

This handoff records the `sim-expression` side of source/drain activator
support. The sim-spec schema, fixtures, validation, and reference adapter define
diagram structure and firing behavior; `sim-expression` owns only the
condition-label grammar consumed by those behaviors.

Do not edit `../sim-engine` from this repository. This repo carries only the
durable label-contract artifact; implementation of endpoint semantics belongs
in `sim-engine`.

## Validated `sim-expression` Contract

The public API is:

```rust
pub fn evaluate_condition(label: &str, value: i64) -> Result<bool, LabelError>;
```

Supported activator condition labels are:

- `==N`, `=N`, and bare `N` for equality.
- `!=N` for inequality.
- `>=N`, `<=N`, `>N`, and `<N` for ordered comparisons.

`N` is a non-negative integer threshold that must fit in `i64`. The supplied
`value` is the controlling pool value chosen by the caller. `sim-expression`
does not inspect diagram nodes, connection endpoints, activation modes, or pool
state directly.

Fixture-aligned examples:

```rust
use sim_expression::evaluate_condition;

assert_eq!(evaluate_condition(">=4", 3), Ok(false));
assert_eq!(evaluate_condition(">=4", 4), Ok(true));

assert_eq!(evaluate_condition(">=3", 2), Ok(false));
assert_eq!(evaluate_condition(">=3", 3), Ok(true));
```

## Required `sim-engine` Behavior

For source and drain activators, `sim-engine` should:

- Select state connections whose origin is a pool and whose target is a source
  or drain.
- Read the origin pool's start-of-step snapshot value for the current step.
- Call `evaluate_condition(label, snapshot_value)` for each inbound activator.
- Treat multiple inbound activators to one target as conjunctive: the target is
  fireable only when all activator conditions pass.
- Inhibit an automatic source when its source-targeted activators fail.
- Inhibit an automatic drain when its drain-targeted activators fail.
- Preserve the engine's dice draw order by not evaluating an inhibited node's
  outgoing or incoming resource labels.

These rules are endpoint and timing semantics. They belong in `sim-engine`,
which has the diagram model and the step snapshot. They should not be moved into
`sim-expression`.

## Boundary Notes

Malformed activator labels such as `D6`, `all`, `+1`, `*`, and `1/3` return
`Err(LabelError::Parse(_))` from `evaluate_condition`.

Ranges (`2..5` and `3-6`) and trigger labels (`*`, `!`) are still deferred
grammar forms in `sim-expression`; they must not be half-parsed for source or
drain activators until those forms are implemented as their own milestones.

Error message text is not stable. Downstream tests should match on
`LabelError` variants, not strings.
