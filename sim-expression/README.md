# sim-expression

The label and expression engine for the node-based resource-economy simulation
platform. It turns a connection's **label** — a small string such as `"2"`,
`"D6"`, `"13"`, or absent — into a deterministic flow-rate value that the
simulation engine (`sim-engine`) consumes.

This crate is a plain, dependency-free Rust library. It is structured as a
`tokenizer → AST → evaluator` pipeline so that new grammar forms are added
*additively* while preserving the public `FlowRate` return contract.

## Current flow-rate scope

The crate implements fixed non-negative integer flow rates (`0`, `2`, `13`),
dice flow rates (`D`, `D6`, `2D`, `2D6`), and the lowercase `all` flow-rate
form. An absent, empty, or whitespace-only label evaluates to the default rate
**`1`**. Every other grammar form (intervals, multipliers, percentages,
conditions and ranges, modifiers, triggers, the math function library, register
formulas) and any WASM build are deferred to later milestones and are added one
form at a time. See the crate docs (`cargo doc --open`) for the per-module
roadmap.

## Public API

`sim-engine` links this crate directly and depends on the following names.
Internal details may be refined, but renaming any of them is a breaking change
that must be coordinated with downstream engine work.

```rust,ignore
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

pub trait Environment {
    fn node_value(&self, id: &str) -> Option<f64>;
    fn default_die(&self) -> Option<u32>;
}

pub trait Rng {
    fn next_u64(&mut self) -> u64;
}

pub enum LabelError {
    Parse(String),
    UnsupportedForm(String),
    OutOfRange(String),
    // non_exhaustive: more variants may be added additively
}
```

### Usage

```rust
use sim_expression::{evaluate_flow_rate, Environment, FlowRate, Rng};

struct NoEnv;
impl Environment for NoEnv {
    fn node_value(&self, _id: &str) -> Option<f64> { None }
    fn default_die(&self) -> Option<u32> { None }
}

struct NoRng;
impl Rng for NoRng {
    fn next_u64(&mut self) -> u64 { 0 }
}

let mut rng = NoRng;
assert_eq!(evaluate_flow_rate("13", &NoEnv, &mut rng), Ok(FlowRate::Fixed(13)));
assert_eq!(evaluate_flow_rate("",   &NoEnv, &mut rng), Ok(FlowRate::Fixed(1))); // absent => default 1
assert_eq!(evaluate_flow_rate("all", &NoEnv, &mut rng), Ok(FlowRate::All));
assert_eq!(evaluate_flow_rate("D6",  &NoEnv, &mut rng), Ok(FlowRate::Fixed(1)));
```

> The canonical, machine-tested version of this example is the doctest on
> `evaluate_flow_rate` (`src/eval.rs`); keep the two in sync.

### Injected interfaces

`Environment` and `Rng` are **injected** into evaluation (never global), so a
run is reproducible from its seed and evaluation stays unit-testable.
Fixed-integer and `all` forms read **neither** at runtime. Dice forms draw from
`Rng`; bare `D`/`yD` also read `Environment::default_die()`.

## Semantics and the error model

| Input | Result |
| --- | --- |
| absent / empty / whitespace-only | `Ok(FlowRate::Fixed(1))` (the default rate) |
| a fixed non-negative integer (`"0"`, `"13"`, `"  7 "`) | `Ok(FlowRate::Fixed(that i64))` |
| dice (`"D6"`, `"2D6"`) | `Ok(FlowRate::Fixed(sum))` after seeded die rolls |
| bare dice (`"D"`, `"2D"`) with a default die | `Ok(FlowRate::Fixed(sum))` after seeded die rolls |
| `all` (including surrounding whitespace) | `Ok(FlowRate::All)` |
| `All`, `ALL`, mixed or adjacent `all` forms | `Err(LabelError::Parse)` |
| malformed / non-numeric / trailing junk / more than one integer | `Err(LabelError::Parse)` |
| a sign or a deferred grammar form (`"-3"`, `"20%"`, …) | `Err(LabelError::Parse)` |
| an integer whose magnitude overflows `i64` or dice magnitude overflows `u32` | `Err(LabelError::OutOfRange)` |
| `D0`, `2D0`, or bare dice without a default die | `Err(LabelError::OutOfRange)` |

Evaluation **never panics** on malformed input — every bad label returns an
`Err(LabelError)`.

**Which error variants current flow-rate evaluation produces.** The tokenizer
has narrow grammar knowledge for implemented forms, so signs, deferred-form
markers, and invalid identifier/casing forms surface as generic `Parse` errors
rather than being half-parsed into form-specific errors. `OutOfRange` is
reached by numeric overflow and invalid dice ranges. `UnsupportedForm` is
defined for the frozen API but **not produced** by current flow-rate evaluation
— it is reserved for later milestones that recognize a specific deferred form
and reject it by name. Match on the variant, not on the (unstable) message text.

## Determinism

Evaluation is deterministic given the injected environment and PRNG stream.
Fixed-integer and `all` forms use no randomness, so the injected `Rng` is never
drawn from for those labels. Dice forms use the contract-pinned modulo-rejection
roll algorithm; the engine owns cross-connection draw order, and a single label
draws left-to-right (`2D6` draws twice).

## Cross-repo rollout

Land this `sim-expression` contract first. The follow-up `sim-engine` change
updates `sim-engine/src/flow.rs` to consume `FlowRate::Fixed(i64)` and
`FlowRate::All`, resolving `All` against origin pool availability at the engine
call site.

## Building and testing

```sh
cargo build
cargo test          # unit + integration tests
cargo doc --open    # full API documentation
```

The crate has no dependencies and needs no network, database, or services. CI
(`.github/workflows/sim-expression-ci.yml`) runs build, test, `fmt --check`,
`clippy -D warnings`, and a broken-doc-link check on every push and pull
request that touches the crate.

## License

MIT — see the repository `LICENSE`.
