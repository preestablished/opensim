# Handoff: modifier labels for `sim-engine`

This handoff is for downstream modifier consumption in `../sim-engine`.
`sim-expression` now parses state-connection modifier labels and exposes the
parsed numerator/denominator through the crate-root public API.

Do not edit `../sim-engine` from this repository. This repo carries only the
durable handoff artifact; implementation belongs in the `sim-engine` repo.

## Validated `sim-expression` Contract

The public API is:

```rust
pub fn evaluate_modifier(label: &str) -> Result<Modifier, LabelError>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Modifier {
    pub numerator: i64,
    pub denominator: i64,
}
```

`Modifier::numerator` carries the sign. `Modifier::denominator` is always
positive; its invariant is `denominator >= 1`.

`evaluate_modifier` takes no `Environment` and no `Rng`. Modifier parsing is
deterministic and does not inspect node state, pool state, connection endpoints,
or randomness.

## Accepted Grammar

`evaluate_modifier` trims surrounding Unicode whitespace, then accepts exactly
one signed modifier:

- `+` parses as `Modifier { numerator: 1, denominator: 1 }`.
- `-` parses as `Modifier { numerator: -1, denominator: 1 }`.
- `+N` and `-N` parse as signed integer modifiers with denominator `1`.
- `+N/D` and `-N/D` parse as signed fractional modifiers.

`N` and `D` are ASCII decimal digit runs. `N` may be zero and has no
leading zeros unless it is exactly `0`. `D` must be positive and has no leading
zeros. Internal whitespace is rejected.

Examples:

```rust
use sim_expression::{evaluate_modifier, Modifier};

assert_eq!(
    evaluate_modifier("+1/3"),
    Ok(Modifier { numerator: 1, denominator: 3 })
);
assert_eq!(
    evaluate_modifier("-2/4"),
    Ok(Modifier { numerator: -2, denominator: 4 })
);
assert_eq!(
    evaluate_modifier("-0"),
    Ok(Modifier { numerator: 0, denominator: 1 })
);
```

Fractional modifiers are returned exactly as parsed; `sim-expression` does not
reduce or normalize numerator/denominator pairs.

## Error Boundaries

Malformed labels return `Err(LabelError::Parse(_))`. These include:

- Empty or whitespace-only labels.
- Unsigned labels such as `3` and `1/3`.
- Leading-zero forms such as `+007` and `+1/03`.
- Internal-whitespace forms such as `+ 1`, `+1 /3`, and `+1/ 3`.
- Zero-denominator forms such as `+1/0`.
- Incomplete or malformed fractions such as `+/3` and `+1/`.
- Deferred or unrelated forms such as `++1`, `+1x`, `+x%`, `+xi`, `-0.3`,
  `>=3`, `D6`, and `all`.

Numerically well-formed magnitudes outside the supported range return
`Err(LabelError::OutOfRange(_))`:

The supported numerator range is `i64::MIN..=i64::MAX`. The supported
denominator range is `1..=i64::MAX`.

- `+9223372036854775807` is accepted as `i64::MAX`.
- `-9223372036854775808` is accepted as `i64::MIN`.
- `+9223372036854775808` returns `OutOfRange`.
- `-9223372036854775809` returns `OutOfRange`.
- `+1/9223372036854775807` is accepted with denominator `i64::MAX`.
- `+1/9223372036854775808` returns `OutOfRange`.

Error message text is not stable. Downstream code and tests should match on
`LabelError` variants, not strings.

## Consumer Responsibilities

`sim-expression` only parses and validates the modifier label. It does not apply
modifier semantics to simulation state.

In particular, `sim-expression` does not define or implement:

- `M * delta_state` application.
- Rounding or rational-to-integer conversion.
- Anchoring rules for the modifier value.
- Latency or tick-order semantics.
- Pool, connection, source, drain, or activation semantics.

Those behaviors belong in `sim-engine`, in the layer that has access to
connection endpoints, node state, pools, activation context, timing, and any
rounding policy.

## Compatibility Notes

Modifier support is additive. Existing public APIs keep their old context:

- `evaluate_flow_rate("+1", env, rng)` remains `Err(LabelError::Parse(_))`.
- `evaluate_condition("+1", value)` remains `Err(LabelError::Parse(_))`.
- `evaluate_condition(">=3", value)` remains a valid condition.
- `evaluate_flow_rate("D6", env, rng)` remains a dice flow-rate label.

Downstream modifier consumers should call `evaluate_modifier` only for labels
that are known to be state-connection modifiers, not as a fallback parser for
flow-rate or condition labels.
