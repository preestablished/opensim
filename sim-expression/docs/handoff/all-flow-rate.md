# Handoff: `FlowRate::All` for `sim-engine`

This handoff is for the next cross-repo rollout step in `../sim-engine`.
`sim-expression` now classifies fixed flow rates and the lowercase `all` form;
`sim-engine` must resolve `all` against engine state.

Do not edit `../sim-engine` from this repository. This repo carries only the
durable handoff artifact; implementation belongs in the `sim-engine` repo.

## Validated `sim-expression` Contract

The public API is:

```rust
pub fn evaluate_flow_rate(
    label: &str,
    env: &impl Environment,
    rng: &mut impl Rng,
) -> Result<FlowRate, LabelError>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum FlowRate {
    Fixed(i64),
    All,
}
```

Current behavior:

- Absent, empty, or whitespace-only labels return `Ok(FlowRate::Fixed(1))`.
- Non-negative integer labels return `Ok(FlowRate::Fixed(n))`.
- The exact lowercase keyword `all` returns `Ok(FlowRate::All)`.
- Surrounding whitespace is accepted, so `" all "` returns `Ok(FlowRate::All)`.
- Casing variants such as `All` and `ALL` return `Err(LabelError::Parse(_))`.
- Adjacent or mixed forms such as `allx`, `xall`, `all 1`, `1 all`, and `all all`
  return `Err(LabelError::Parse(_))`.
- Overflowing integer literals return `Err(LabelError::OutOfRange(_))`.
- Dice forms such as `D6` and `2D6` return `Ok(FlowRate::Fixed(sum))` after
  seeded die rolls; bare `D`/`2D` use `Environment::default_die()`.
- Deferred forms such as `20%` and `1|4` still return `Err(LabelError::Parse(_))`.
- Fixed-rate and `all` classification read neither `Environment` nor `Rng`;
  dice reads `Rng` and bare dice reads `Environment`. `sim-expression` does not
  inspect origin pool availability.

Examples below assume existing `env` and `rng` bindings at the call site:

```rust
assert_eq!(evaluate_flow_rate("13", env, rng), Ok(FlowRate::Fixed(13)));
assert_eq!(evaluate_flow_rate("", env, rng), Ok(FlowRate::Fixed(1)));
assert_eq!(evaluate_flow_rate(" all ", env, rng), Ok(FlowRate::All));
assert!(matches!(
    evaluate_flow_rate("All", env, rng),
    Err(LabelError::Parse(_))
));
```

## Required `sim-engine` Change

Update `../sim-engine/src/flow.rs` where `resolve_flow_rate` consumes
`evaluate_flow_rate`.

The old shape returned the expression result directly as a fixed integer. The
new shape must match the `FlowRate` result:

```rust
match evaluate_flow_rate(label, env, rng)? {
    FlowRate::Fixed(n) => Ok(n),
    FlowRate::All => {
        // Resolve against the connected origin pool's currently available
        // supply at the engine call site.
        Ok(available_from_connected_origin_pool)
    }
    _ => Err(unexpected_future_flow_rate_variant_error),
}
```

Implementation requirements for `sim-engine`:

- Import and match `sim_expression::FlowRate`.
- Preserve existing fixed-rate behavior through `FlowRate::Fixed(n)`.
- Resolve `FlowRate::All` in `sim-engine`, not `sim-expression`.
- Use the connected origin pool's available supply at the same point where
  normal flow-rate resolution has access to connection endpoints and pool state.
- Do not treat `FlowRate::All` as a sentinel integer such as `i64::MAX`.
- Keep invalid casing and mixed forms as expression parse errors; do not add
  separate engine-side parsing for `all`.
- Because `FlowRate` is `#[non_exhaustive]`, downstream matches should include
  a wildcard or otherwise be prepared for future variants.

The `sim-engine` tests should cover fixed-rate regressions, lowercase `all`,
pool-limited all movement, empty-origin behavior, casing/mixed-form parse
errors, and that `sim-expression` remains responsible only for label
classification.
