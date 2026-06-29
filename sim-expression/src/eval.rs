//! The evaluator and the public [`evaluate_flow_rate`],
//! [`evaluate_condition`], [`evaluate_modifier`], [`evaluate_trigger`], and
//! [`evaluate_formula`] entry points.
//!
//! This module ties the pipeline together: it parses the [`token`](crate::token)
//! stream into an [`ast`](crate::ast) node and evaluates that node to a public
//! result. [`evaluate_flow_rate`], [`evaluate_condition`], [`evaluate_modifier`],
//! [`evaluate_trigger`], and [`evaluate_formula`] are frozen public APIs that
//! `sim-engine` links against.
//!
//! # Flow-rate semantics
//!
//! - An absent, empty, or whitespace-only label evaluates to the default rate
//!   `1` (per `04-connections.md`).
//! - A fixed non-negative integer literal evaluates to that `i64`.
//! - A dice label (`D`, `Dx`, `yD`, `yDx`) rolls from the injected [`Rng`] and
//!   evaluates to the summed [`FlowRate::Fixed`] result. Bare `D`/`yD` resolves
//!   its face count from [`Environment::default_die`].
//! - The exact lowercase `all` keyword evaluates to [`FlowRate::All`].
//! - Anything else is a [`LabelError`]: malformed input and more-than-one
//!   flow-rate form are [`LabelError::Parse`]; integer/dice magnitudes that
//!   overflow or invalid die face counts are [`LabelError::OutOfRange`].
//!
//! # Condition semantics
//!
//! - A condition label is an operator plus a non-negative integer threshold:
//!   `==N`, `!=N`, `>=N`, `<=N`, `>N`, `<N`, or `=N`.
//! - A bare integer `N` is equality (`==N`) in activator/gate-trigger context.
//! - The left-hand side is implicit: callers pass a caller-supplied integer
//!   value as the `value` argument to [`evaluate_condition`].
//! - Source and drain activation use the same label semantics. `sim-engine`
//!   supplies the controlling pool's start-of-step snapshot value; target type,
//!   inhibition, and conjunction across multiple activators are downstream
//!   engine behavior.
//! - Conditions are deterministic and read no [`Environment`] and draw no
//!   [`Rng`].
//! - Ranges and richer expression forms are not part of this entry point yet and
//!   return [`LabelError::Parse`].
//!
//! # Modifier semantics
//!
//! - A modifier label is a signed integer or fraction: `+`, `-`, `+N`, `-N`,
//!   `+N/D`, or `-N/D`.
//! - Bare `+` and `-` are shorthand for `+1` and `-1`.
//! - The sign applies to the numerator. The denominator must be positive and is
//!   represented in [`Modifier::denominator`].
//! - `sim-expression` only parses and returns the numerator/denominator pair;
//!   downstream `sim-engine` applies the domain-specific modifier semantics.
//! - Modifiers are deterministic and read no [`Environment`] and draw no
//!   [`Rng`].
//! - Malformed modifier labels return [`LabelError::Parse`]. Numeric magnitudes
//!   outside the supported range return [`LabelError::OutOfRange`].
//!
//! # Trigger semantics
//!
//! - A trigger label is either `*` (forward) or `!` (reverse).
//! - `sim-expression` only classifies the label as [`TriggerKind::Forward`] or
//!   [`TriggerKind::Reverse`]; downstream `sim-engine` owns firing semantics.
//! - Triggers are deterministic and read no [`Environment`] and draw no [`Rng`].
//! - Malformed trigger labels return [`LabelError::Parse`].
//!
//! # Formula semantics
//!
//! - A register formula is one or more `VAR OP INT` terms joined by standalone
//!   lowercase `and`, for example `a>3 and b==0`.
//! - `VAR` is a single lowercase ASCII letter. The evaluator reads its value via
//!   [`Environment::node_value`] using the letter as the node id.
//! - The variable value is truncated toward zero to `i64` at the comparison
//!   point, then compared to the integer threshold with the same comparison
//!   semantics as [`evaluate_condition`].
//! - The public result is numeric boolean: `1.0` if every term is true, else
//!   `0.0`.
//! - Formula evaluation is deterministic and draws no [`Rng`].
//!
//! ## Which error variants are reachable now
//!
//! The error model defines three variants, but current flow-rate evaluation only
//! *produces* two of them. Because the tokenizer has narrow grammar knowledge,
//! every unrecognized character — a sign (`-3`), a percent/interval marker
//! (`20%`), an operator, or an invalid `all` casing/identifier form — is a
//! generic [`LabelError::Parse`], not a form-specific error. This is deliberate:
//! the bootstrap spec forbids *half-parsing* deferred forms just to label them.
//! Consequently:
//!
//! - [`LabelError::OutOfRange`] is reached by integer/dice magnitude overflow,
//!   invalid zero-sided dice, and bare dice labels without a configured default
//!   die.
//! - [`LabelError::UnsupportedForm`] is defined for the frozen API but is **not
//!   produced** by current flow-rate evaluation; it is reserved for later
//!   milestones that recognize a specific deferred form and reject it by name.
//!
//! # Determinism
//!
//! Evaluation is deterministic given the injected [`Environment`] and [`Rng`]
//! stream. Fixed-integer and `all` forms read neither input and consume no RNG
//! draws. Dice forms draw from the RNG; bare dice forms also read the
//! environment's default die. Conditions are pure functions of `(label, value)`.
//! Modifiers and triggers are pure parses of `label`. Formulas are pure
//! functions of `(formula, env)`.
//!
use crate::ast::{ConditionOp, Expr, FormulaTerm};
use crate::env::Environment;
use crate::error::LabelError;
use crate::rng::Rng;
use crate::token::{
    tokenize, tokenize_condition, tokenize_formula, tokenize_modifier, tokenize_trigger, Token,
};

/// A classified resource flow-rate label.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum FlowRate {
    /// A fixed non-negative integer flow rate.
    Fixed(i64),
    /// Saturate to all resources available at the engine call site.
    All,
}

/// A classified state-connection modifier label.
///
/// The numerator carries the sign. The denominator invariant is
/// `denominator >= 1`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Modifier {
    /// The signed modifier numerator.
    pub numerator: i64,
    /// The positive modifier denominator.
    pub denominator: i64,
}

/// A classified state-connection trigger label.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TriggerKind {
    /// The forward `*` trigger form.
    Forward,
    /// The reverse `!` trigger form.
    Reverse,
}

/// Evaluate a connection `label` into its flow rate.
///
/// This is the frozen public entry point. See the [module docs](self) for the
/// full flow-rate semantics and error behavior.
///
/// `env` and `rng` are part of the frozen signature. Fixed-integer and `all`
/// forms ignore them; dice forms use `rng`, and bare `D`/`yD` also use
/// `env.default_die()`.
///
/// # Examples
///
/// ```
/// use sim_expression::{evaluate_flow_rate, Environment, FlowRate, Rng};
///
/// // A downstream caller supplies its own Environment and Rng. Current
/// // Fixed-integer and all forms read neither; dice forms read from rng.
/// struct NoEnv;
/// impl Environment for NoEnv {
///     fn node_value(&self, _id: &str) -> Option<f64> { None }
///     fn default_die(&self) -> Option<u32> { None }
/// }
/// struct NoRng;
/// impl Rng for NoRng {
///     fn next_u64(&mut self) -> u64 { 0 }
/// }
///
/// let mut rng = NoRng;
/// assert_eq!(evaluate_flow_rate("13", &NoEnv, &mut rng), Ok(FlowRate::Fixed(13)));
/// assert_eq!(evaluate_flow_rate("", &NoEnv, &mut rng), Ok(FlowRate::Fixed(1))); // absent -> default 1
/// assert_eq!(evaluate_flow_rate("all", &NoEnv, &mut rng), Ok(FlowRate::All));
/// assert_eq!(evaluate_flow_rate("D6", &NoEnv, &mut rng), Ok(FlowRate::Fixed(1)));
/// ```
pub fn evaluate_flow_rate(
    label: &str,
    env: &impl Environment,
    rng: &mut impl Rng,
) -> Result<FlowRate, LabelError> {
    let tokens = tokenize(label)?;
    let expr = parse(&tokens)?;
    eval(&expr, env, rng)
}

/// Evaluate an activator condition `label` against an integer `value`.
///
/// This is the frozen public entry point for condition labels. The supplied
/// `value` is the caller-supplied integer value; the label contains only the
/// operator and threshold. Conditions are deterministic, so this entry point
/// takes no [`Environment`] and no [`Rng`].
///
/// Supported forms are `==N`, `!=N`, `>=N`, `<=N`, `>N`, `<N`, `=N`, and a bare
/// `N` interpreted as equality. `N` must be a non-negative integer that fits in
/// `i64`. Malformed condition labels return [`LabelError::Parse`]; over-range
/// thresholds return [`LabelError::OutOfRange`].
///
/// # Examples
///
/// ```
/// use sim_expression::evaluate_condition;
///
/// assert_eq!(evaluate_condition(">=3", 4), Ok(true));
/// assert_eq!(evaluate_condition("<3", 4), Ok(false));
/// assert_eq!(evaluate_condition("=4", 4), Ok(true));
/// assert_eq!(evaluate_condition("4", 4), Ok(true)); // bare integer means ==4
/// ```
pub fn evaluate_condition(label: &str, value: i64) -> Result<bool, LabelError> {
    let tokens = tokenize_condition(label)?;
    let expr = parse_condition(&tokens)?;
    eval_condition(&expr, value)
}

/// Parse a state-connection modifier `label`.
///
/// This entry point takes no [`Environment`] and no [`Rng`] because modifier
/// labels are deterministic. Supported forms are `+`, `-`, `+N`, `-N`, `+N/D`,
/// and `-N/D`. Bare signs map to `+1/1` and `-1/1`; integer modifiers use
/// denominator `1`; fractional modifiers keep the supplied positive
/// denominator.
///
/// `N` may be zero, so `-0` evaluates to `0/1`. Numerators must fit in `i64`,
/// including `-9223372036854775808`; denominators must be positive and fit in
/// `i64`. Malformed modifier labels return [`LabelError::Parse`], while
/// over-range magnitudes return [`LabelError::OutOfRange`].
///
/// `sim-expression` stops at parsing the numerator and denominator. Downstream
/// `sim-engine` applies the domain-specific modifier semantics to resource
/// values.
///
/// # Examples
///
/// ```
/// use sim_expression::{evaluate_modifier, Modifier};
///
/// assert_eq!(
///     evaluate_modifier("+1/3"),
///     Ok(Modifier { numerator: 1, denominator: 3 })
/// );
/// assert_eq!(
///     evaluate_modifier("-"),
///     Ok(Modifier { numerator: -1, denominator: 1 })
/// );
/// ```
pub fn evaluate_modifier(label: &str) -> Result<Modifier, LabelError> {
    let tokens = tokenize_modifier(label)?;
    let expr = parse_modifier(&tokens)?;
    eval_modifier(&expr)
}

/// Parse a state-connection trigger `label`.
///
/// This entry point takes no [`Environment`] and no [`Rng`] because trigger
/// labels are deterministic. Supported forms are `*` for a forward trigger and
/// `!` for a reverse trigger. Surrounding whitespace is accepted. Malformed
/// trigger labels return [`LabelError::Parse`].
///
/// `sim-expression` stops at classifying the label. Downstream `sim-engine`
/// applies trigger firing semantics.
///
/// # Examples
///
/// ```
/// use sim_expression::{evaluate_trigger, TriggerKind};
///
/// assert_eq!(evaluate_trigger("*"), Ok(TriggerKind::Forward));
/// assert_eq!(evaluate_trigger("!"), Ok(TriggerKind::Reverse));
/// ```
pub fn evaluate_trigger(label: &str) -> Result<TriggerKind, LabelError> {
    let tokens = tokenize_trigger(label)?;
    let expr = parse_trigger(&tokens)?;
    eval_trigger(&expr)
}

/// Evaluate a passive-register `formula` against values from `env`.
///
/// This is the frozen public entry point for register formulas. Supported forms
/// are one or more `VAR OP INT` terms joined by standalone lowercase `and`,
/// where `VAR` is a single lowercase ASCII letter and `OP` is `==`, `!=`, `>=`,
/// `<=`, `>`, `<`, or the single-`=` alias for equality. Each variable is read
/// from [`Environment::node_value`] using the letter as the node id, truncated
/// toward zero to `i64`, then compared to the integer threshold.
///
/// The result is numeric boolean: `1.0` when every term is true, otherwise
/// `0.0`. This entry point is deterministic and draws no [`Rng`].
///
/// # Examples
///
/// ```
/// use sim_expression::{evaluate_formula, Environment};
///
/// struct Env;
/// impl Environment for Env {
///     fn node_value(&self, id: &str) -> Option<f64> {
///         match id {
///             "a" => Some(4.0),
///             "b" => Some(0.0),
///             _ => None,
///         }
///     }
///     fn default_die(&self) -> Option<u32> { None }
/// }
///
/// assert_eq!(evaluate_formula("a>3 and b==0", &Env), Ok(1.0));
/// ```
pub fn evaluate_formula(formula: &str, env: &impl Environment) -> Result<f64, LabelError> {
    let tokens = tokenize_formula(formula)?;
    let expr = parse_formula(&tokens)?;
    eval_formula(&expr, env)
}

/// Parse a token slice into the flow-rate AST.
///
/// An empty slice (absent/empty/whitespace-only label) yields the default rate.
/// Exactly one integer token yields that fixed rate; exactly one dice token
/// yields that dice form; exactly one `all` token yields the all-resource form.
/// More than one token means trailing junk or multiple values, which the
/// single-rate grammar rejects.
fn parse(tokens: &[Token]) -> Result<Expr, LabelError> {
    match tokens {
        [] => Ok(Expr::FixedRate(1)),
        // The tokenizer only produces non-negative integers (it does not
        // tokenize a sign), so `n >= 0` holds by construction here.
        [Token::Integer(n)] => Ok(Expr::FixedRate(*n)),
        [Token::Dice { count, sides }] => Ok(Expr::Dice {
            count: *count,
            sides: *sides,
        }),
        [Token::All] => Ok(Expr::All),
        _ => Err(LabelError::Parse(format!(
            "expected a single flow-rate form, found {} tokens",
            tokens.len()
        ))),
    }
}

/// Parse a token slice into the condition AST.
///
/// Exactly one integer token is a bare-equality condition. Exactly one
/// comparison operator followed by exactly one integer is an explicit
/// comparison condition. Every other token shape is malformed in condition
/// context.
fn parse_condition(tokens: &[Token]) -> Result<Expr, LabelError> {
    let condition = match tokens {
        [Token::Integer(threshold)] => Some((ConditionOp::Equal, *threshold)),
        [Token::Equal, Token::Integer(threshold)] => Some((ConditionOp::Equal, *threshold)),
        [Token::NotEqual, Token::Integer(threshold)] => Some((ConditionOp::NotEqual, *threshold)),
        [Token::GreaterOrEqual, Token::Integer(threshold)] => {
            Some((ConditionOp::GreaterOrEqual, *threshold))
        }
        [Token::LessOrEqual, Token::Integer(threshold)] => {
            Some((ConditionOp::LessOrEqual, *threshold))
        }
        [Token::GreaterThan, Token::Integer(threshold)] => {
            Some((ConditionOp::GreaterThan, *threshold))
        }
        [Token::LessThan, Token::Integer(threshold)] => Some((ConditionOp::LessThan, *threshold)),
        _ => None,
    };

    condition
        .map(|(op, threshold)| Expr::Condition { op, threshold })
        .ok_or_else(|| {
            LabelError::Parse(format!(
                "expected a single condition form, found {} tokens",
                tokens.len()
            ))
        })
}

/// Parse a token slice into the modifier AST.
///
/// Exactly one modifier token yields that modifier form. Every other token shape
/// is malformed in modifier context.
fn parse_modifier(tokens: &[Token]) -> Result<Expr, LabelError> {
    match tokens {
        [Token::Modifier {
            numerator,
            denominator,
        }] => Ok(Expr::Modifier {
            numerator: *numerator,
            denominator: *denominator,
        }),
        _ => Err(LabelError::Parse(format!(
            "expected a single modifier form, found {} tokens",
            tokens.len()
        ))),
    }
}

/// Parse a token slice into the trigger AST.
///
/// Exactly one trigger token yields that trigger form. Every other token shape
/// is malformed in trigger context.
fn parse_trigger(tokens: &[Token]) -> Result<Expr, LabelError> {
    match tokens {
        [Token::Star] => Ok(Expr::Trigger { reverse: false }),
        [Token::Bang] => Ok(Expr::Trigger { reverse: true }),
        _ => Err(LabelError::Parse(format!(
            "expected a single trigger form, found {} tokens",
            tokens.len()
        ))),
    }
}

/// Parse a token slice into the formula AST.
///
/// A formula is one `VAR OP INT` term followed by zero or more `and VAR OP INT`
/// tails. Every other token shape is malformed in formula context.
fn parse_formula(tokens: &[Token]) -> Result<Expr, LabelError> {
    let mut terms = Vec::new();
    let mut index = 0;

    terms.push(parse_formula_term(
        tokens
            .get(index..index + 3)
            .ok_or_else(|| LabelError::Parse("expected formula term".to_string()))?,
    )?);
    index += 3;

    while index < tokens.len() {
        if !matches!(tokens.get(index), Some(Token::And)) {
            return Err(LabelError::Parse(
                "expected 'and' between formula terms".to_string(),
            ));
        }
        index += 1;

        terms.push(parse_formula_term(
            tokens.get(index..index + 3).ok_or_else(|| {
                LabelError::Parse("expected formula term after 'and'".to_string())
            })?,
        )?);
        index += 3;
    }

    Ok(Expr::Formula(terms))
}

fn parse_formula_term(tokens: &[Token]) -> Result<FormulaTerm, LabelError> {
    let [Token::Variable(variable), op_token, Token::Integer(threshold)] = tokens else {
        return Err(LabelError::Parse("expected formula term".to_string()));
    };

    let op = token_to_condition_op(op_token).ok_or_else(|| {
        LabelError::Parse("expected comparison operator in formula term".to_string())
    })?;

    Ok(FormulaTerm {
        variable: *variable,
        op,
        threshold: *threshold,
    })
}

fn token_to_condition_op(token: &Token) -> Option<ConditionOp> {
    match token {
        Token::Equal => Some(ConditionOp::Equal),
        Token::NotEqual => Some(ConditionOp::NotEqual),
        Token::GreaterOrEqual => Some(ConditionOp::GreaterOrEqual),
        Token::LessOrEqual => Some(ConditionOp::LessOrEqual),
        Token::GreaterThan => Some(ConditionOp::GreaterThan),
        Token::LessThan => Some(ConditionOp::LessThan),
        _ => None,
    }
}

/// Evaluate an AST node to its flow rate.
fn eval(expr: &Expr, env: &impl Environment, rng: &mut impl Rng) -> Result<FlowRate, LabelError> {
    match expr {
        Expr::FixedRate(n) => Ok(FlowRate::Fixed(*n)),
        Expr::Dice { count, sides } => {
            let faces = (*sides)
                .or_else(|| env.default_die())
                .ok_or_else(|| LabelError::OutOfRange("no default die configured".to_string()))?;
            if faces == 0 {
                return Err(LabelError::OutOfRange(
                    "a die needs at least 1 face".to_string(),
                ));
            }

            let mut sum = 0_i64;
            for _ in 0..*count {
                let roll = roll(rng, faces) as i64;
                sum = sum.saturating_add(roll);
            }
            Ok(FlowRate::Fixed(sum))
        }
        Expr::All => Ok(FlowRate::All),
        Expr::Condition { .. } => Err(LabelError::Parse(
            "condition expression cannot be evaluated as a flow rate".to_string(),
        )),
        Expr::Modifier { .. } => Err(LabelError::Parse(
            "modifier expression cannot be evaluated as a flow rate".to_string(),
        )),
        Expr::Trigger { .. } => Err(LabelError::Parse(
            "trigger expression cannot be evaluated as a flow rate".to_string(),
        )),
        Expr::Formula(_) => Err(LabelError::Parse(
            "formula expression cannot be evaluated as a flow rate".to_string(),
        )),
    }
}

/// Evaluate an AST node to its condition result.
fn eval_condition(expr: &Expr, value: i64) -> Result<bool, LabelError> {
    let Expr::Condition { op, threshold } = expr else {
        return Err(LabelError::Parse(
            "flow-rate expression cannot be evaluated as a condition".to_string(),
        ));
    };

    Ok(compare_condition(*op, value, *threshold))
}

fn compare_condition(op: ConditionOp, value: i64, threshold: i64) -> bool {
    match op {
        ConditionOp::Equal => value == threshold,
        ConditionOp::NotEqual => value != threshold,
        ConditionOp::GreaterOrEqual => value >= threshold,
        ConditionOp::LessOrEqual => value <= threshold,
        ConditionOp::GreaterThan => value > threshold,
        ConditionOp::LessThan => value < threshold,
    }
}

/// Evaluate an AST node to its modifier result.
fn eval_modifier(expr: &Expr) -> Result<Modifier, LabelError> {
    let Expr::Modifier {
        numerator,
        denominator,
    } = expr
    else {
        return Err(LabelError::Parse(
            "non-modifier expression cannot be evaluated as a modifier".to_string(),
        ));
    };

    if *denominator < 1 {
        return Err(LabelError::OutOfRange(
            "modifier denominator must be at least 1".to_string(),
        ));
    }

    Ok(Modifier {
        numerator: *numerator,
        denominator: *denominator,
    })
}

/// Evaluate an AST node to its trigger result.
fn eval_trigger(expr: &Expr) -> Result<TriggerKind, LabelError> {
    let Expr::Trigger { reverse } = expr else {
        return Err(LabelError::Parse(
            "non-trigger expression cannot be evaluated as a trigger".to_string(),
        ));
    };

    Ok(if *reverse {
        TriggerKind::Reverse
    } else {
        TriggerKind::Forward
    })
}

/// Evaluate an AST node to its numeric boolean formula result.
fn eval_formula(expr: &Expr, env: &impl Environment) -> Result<f64, LabelError> {
    let Expr::Formula(terms) = expr else {
        return Err(LabelError::Parse(
            "non-formula expression cannot be evaluated as a formula".to_string(),
        ));
    };

    for term in terms {
        let id = term.variable.to_string();
        let value = env
            .node_value(&id)
            .ok_or_else(|| LabelError::Parse(format!("unbound formula variable '{id}'")))?;
        let coerced = value.trunc() as i64;
        if !compare_condition(term.op, coerced, term.threshold) {
            return Ok(0.0);
        }
    }

    Ok(1.0)
}

fn roll(rng: &mut impl Rng, faces: u32) -> u64 {
    let n = u64::from(faces);
    let rem = ((u64::MAX % n) + 1) % n;
    loop {
        let x = rng.next_u64();
        if x <= u64::MAX - rem {
            return (x % n) + 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TestEnv;
    impl Environment for TestEnv {
        fn node_value(&self, _id: &str) -> Option<f64> {
            None
        }
        fn default_die(&self) -> Option<u32> {
            None
        }
    }

    /// A counting RNG so tests can observe whether evaluation drew from it.
    struct CountingRng {
        draws: u64,
    }
    impl Rng for CountingRng {
        fn next_u64(&mut self) -> u64 {
            self.draws += 1;
            self.draws
        }
    }

    fn eval_label(label: &str) -> Result<FlowRate, LabelError> {
        evaluate_flow_rate(label, &TestEnv, &mut CountingRng { draws: 0 })
    }

    fn assert_modifier_parse_error(label: &str) {
        assert!(
            matches!(evaluate_modifier(label), Err(LabelError::Parse(_))),
            "expected modifier Parse error for {label:?}"
        );
    }

    fn assert_modifier_out_of_range(label: &str) {
        assert!(
            matches!(evaluate_modifier(label), Err(LabelError::OutOfRange(_))),
            "expected modifier OutOfRange error for {label:?}"
        );
    }

    fn assert_trigger_parse_error(label: &str) {
        assert!(
            matches!(evaluate_trigger(label), Err(LabelError::Parse(_))),
            "expected trigger Parse error for {label:?}"
        );
    }

    #[test]
    fn absent_or_empty_label_defaults_to_one() {
        assert_eq!(eval_label(""), Ok(FlowRate::Fixed(1)));
        assert_eq!(eval_label("   "), Ok(FlowRate::Fixed(1)));
        assert_eq!(eval_label("\t\n"), Ok(FlowRate::Fixed(1)));
    }

    #[test]
    fn fixed_integer_evaluates_to_itself() {
        assert_eq!(eval_label("0"), Ok(FlowRate::Fixed(0)));
        // An explicit "1" yields the same value as the absent-label default;
        // the equivalence is deliberate (both are Fixed(1) at the API boundary).
        assert_eq!(eval_label("1"), Ok(FlowRate::Fixed(1)));
        assert_eq!(eval_label("2"), Ok(FlowRate::Fixed(2)));
        assert_eq!(eval_label("13"), Ok(FlowRate::Fixed(13)));
        assert_eq!(eval_label("  13  "), Ok(FlowRate::Fixed(13)));
    }

    #[test]
    fn lowercase_all_evaluates_to_all_flow_rate() {
        assert_eq!(eval_label("all"), Ok(FlowRate::All));
        assert_eq!(eval_label(" all "), Ok(FlowRate::All));
    }

    #[test]
    fn i64_max_flows_through_public_api_and_one_past_overflows() {
        // Pin the overflow boundary at the public surface, not just the lexer.
        assert_eq!(
            eval_label("9223372036854775807"),
            Ok(FlowRate::Fixed(i64::MAX))
        );
        assert!(matches!(
            eval_label("9223372036854775808"),
            Err(LabelError::OutOfRange(_))
        ));
    }

    #[test]
    fn garbage_and_trailing_junk_are_parse_errors() {
        assert!(matches!(eval_label("12x"), Err(LabelError::Parse(_))));
        assert!(matches!(eval_label("abc"), Err(LabelError::Parse(_))));
        // More than one integer (single-rate grammar).
        assert!(matches!(eval_label("1 2"), Err(LabelError::Parse(_))));
        for bad in ["all 1", "1 all", "all all", "allx"] {
            assert!(
                matches!(eval_label(bad), Err(LabelError::Parse(_))),
                "expected Parse for {bad:?}"
            );
        }
    }

    #[test]
    fn negative_and_deferred_forms_are_parse_errors() {
        // Signs and deferred forms are not tokenized, so they surface as generic
        // Parse errors rather than OutOfRange/UnsupportedForm.
        for bad in ["-3", "20%", "1|3", "2*3", "1:2"] {
            assert!(
                matches!(eval_label(bad), Err(LabelError::Parse(_))),
                "expected Parse for {bad:?}"
            );
        }
    }

    #[test]
    fn all_keyword_is_lowercase_only() {
        for bad in ["All", "ALL"] {
            assert!(
                matches!(eval_label(bad), Err(LabelError::Parse(_))),
                "expected Parse for {bad:?}"
            );
        }
    }

    #[test]
    fn integer_overflow_is_out_of_range() {
        assert!(matches!(
            eval_label("99999999999999999999"),
            Err(LabelError::OutOfRange(_))
        ));
    }

    #[test]
    fn fixed_and_all_evaluation_do_not_draw_rng() {
        // Same deterministic label evaluates identically regardless of RNG state...
        let mut rng_a = CountingRng { draws: 0 };
        let mut rng_b = CountingRng { draws: 1_000 };
        assert_eq!(
            evaluate_flow_rate("7", &TestEnv, &mut rng_a),
            evaluate_flow_rate("7", &TestEnv, &mut rng_b)
        );
        assert_eq!(
            evaluate_flow_rate("all", &TestEnv, &mut rng_a),
            Ok(FlowRate::All)
        );
        // ...and the RNG is never drawn from by deterministic forms.
        assert_eq!(rng_a.draws, 0);
        assert_eq!(rng_b.draws, 1_000);
    }

    #[test]
    fn explicit_dice_rolls_from_rng() {
        let mut rng = CountingRng { draws: 0 };
        assert_eq!(
            evaluate_flow_rate("D6", &TestEnv, &mut rng),
            Ok(FlowRate::Fixed(2))
        );
        assert_eq!(rng.draws, 1);
    }

    #[test]
    fn bare_dice_uses_default_die() {
        struct SixSidedEnv;
        impl Environment for SixSidedEnv {
            fn node_value(&self, _id: &str) -> Option<f64> {
                None
            }
            fn default_die(&self) -> Option<u32> {
                Some(6)
            }
        }

        let mut rng = CountingRng { draws: 0 };
        assert_eq!(
            evaluate_flow_rate("D", &SixSidedEnv, &mut rng),
            Ok(FlowRate::Fixed(2))
        );
        assert_eq!(
            evaluate_flow_rate("2D", &SixSidedEnv, &mut rng),
            Ok(FlowRate::Fixed(7))
        );
        assert_eq!(rng.draws, 3);
    }

    #[test]
    fn invalid_dice_faces_are_out_of_range() {
        assert!(matches!(eval_label("D"), Err(LabelError::OutOfRange(_))));
        assert!(matches!(eval_label("D0"), Err(LabelError::OutOfRange(_))));
    }

    #[test]
    fn condition_operators_compare_origin_value_to_threshold() {
        for (label, value, expected) in [
            ("==3", 3, true),
            ("==3", 4, false),
            ("=3", 3, true),
            ("=3", 4, false),
            ("3", 3, true),
            ("3", 4, false),
            ("!=3", 4, true),
            ("!=3", 3, false),
            (">=3", 3, true),
            (">=3", 2, false),
            ("<=3", 3, true),
            ("<=3", 4, false),
            (">3", 4, true),
            (">3", 3, false),
            ("<3", 2, true),
            ("<3", 3, false),
        ] {
            assert_eq!(
                evaluate_condition(label, value),
                Ok(expected),
                "condition mismatch for {label:?} against {value}"
            );
        }
    }

    #[test]
    fn condition_whitespace_is_accepted_around_operator_and_threshold() {
        assert_eq!(evaluate_condition("  >=  3  ", 4), Ok(true));
        assert_eq!(evaluate_condition("\t<\n3", 2), Ok(true));
        assert_eq!(evaluate_condition("  3  ", 3), Ok(true));
    }

    #[test]
    fn bare_integer_diverges_by_context() {
        assert_eq!(eval_label("3"), Ok(FlowRate::Fixed(3)));
        assert_eq!(evaluate_condition("3", 3), Ok(true));
        assert_eq!(evaluate_condition("3", 4), Ok(false));
    }

    #[test]
    fn modifier_signs_integers_and_fractions_evaluate() {
        for (label, expected) in [
            (
                "+",
                Modifier {
                    numerator: 1,
                    denominator: 1,
                },
            ),
            (
                "-",
                Modifier {
                    numerator: -1,
                    denominator: 1,
                },
            ),
            (
                "+0",
                Modifier {
                    numerator: 0,
                    denominator: 1,
                },
            ),
            (
                "-0",
                Modifier {
                    numerator: 0,
                    denominator: 1,
                },
            ),
            (
                "+12",
                Modifier {
                    numerator: 12,
                    denominator: 1,
                },
            ),
            (
                "-12",
                Modifier {
                    numerator: -12,
                    denominator: 1,
                },
            ),
            (
                "+1/3",
                Modifier {
                    numerator: 1,
                    denominator: 3,
                },
            ),
            (
                "-2/4",
                Modifier {
                    numerator: -2,
                    denominator: 4,
                },
            ),
            (
                "-0/7",
                Modifier {
                    numerator: 0,
                    denominator: 7,
                },
            ),
        ] {
            assert_eq!(
                evaluate_modifier(label),
                Ok(expected),
                "modifier mismatch for {label:?}"
            );
        }
    }

    #[test]
    fn modifier_trims_surrounding_whitespace_only() {
        assert_eq!(
            evaluate_modifier(" \t+1/3\n "),
            Ok(Modifier {
                numerator: 1,
                denominator: 3
            })
        );

        for label in ["+ 1", "+1 /3", "+1/ 3"] {
            assert!(
                matches!(evaluate_modifier(label), Err(LabelError::Parse(_))),
                "expected modifier Parse error for {label:?}"
            );
        }
    }

    #[test]
    fn modifier_accepts_unicode_surrounding_whitespace_for_fractional_anchors() {
        assert_eq!(
            evaluate_modifier("\u{2003}+1/3\u{2029}"),
            Ok(Modifier {
                numerator: 1,
                denominator: 3
            })
        );
        assert_eq!(
            evaluate_modifier("\u{3000}-2/4\u{00A0}"),
            Ok(Modifier {
                numerator: -2,
                denominator: 4
            })
        );
    }

    #[test]
    fn modifier_rejects_internal_unicode_whitespace() {
        for label in [
            "+\u{00A0}1",
            "+1\u{2009}/3",
            "+1/\u{2003}3",
            "-2/\u{2028}4",
            "-2\u{3000}/4",
            "+1/3\u{00A0}x",
        ] {
            assert_modifier_parse_error(label);
        }
    }

    #[test]
    fn modifier_rejects_leading_zero_forms_publicly() {
        assert_eq!(eval_label("007"), Ok(FlowRate::Fixed(7)));
        assert_eq!(eval_label("000"), Ok(FlowRate::Fixed(0)));

        for label in [
            "+00",
            "-00",
            "+007",
            "-007",
            "+01/2",
            "-01/2",
            "+1/02",
            "-1/02",
            "+0000000000000000000000000",
        ] {
            assert_modifier_parse_error(label);
        }
    }

    #[test]
    fn modifier_numeric_boundaries_flow_through_public_api() {
        assert_eq!(
            evaluate_modifier("+9223372036854775807"),
            Ok(Modifier {
                numerator: i64::MAX,
                denominator: 1
            })
        );
        assert_eq!(
            evaluate_modifier("-9223372036854775808"),
            Ok(Modifier {
                numerator: i64::MIN,
                denominator: 1
            })
        );
        assert_eq!(
            evaluate_modifier("+1/9223372036854775807"),
            Ok(Modifier {
                numerator: 1,
                denominator: i64::MAX
            })
        );

        for label in [
            "+9223372036854775808",
            "-9223372036854775809",
            "+1/9223372036854775808",
        ] {
            assert!(
                matches!(evaluate_modifier(label), Err(LabelError::OutOfRange(_))),
                "expected modifier OutOfRange error for {label:?}"
            );
        }
    }

    #[test]
    fn modifier_public_api_pins_additional_overflow_boundaries() {
        assert_eq!(
            evaluate_modifier("-9223372036854775808/1"),
            Ok(Modifier {
                numerator: i64::MIN,
                denominator: 1
            })
        );
        assert_eq!(
            evaluate_modifier("-9223372036854775808/9223372036854775807"),
            Ok(Modifier {
                numerator: i64::MIN,
                denominator: i64::MAX
            })
        );

        for label in [
            "+18446744073709551616",
            "-18446744073709551616",
            "+9223372036854775808/1",
            "-9223372036854775809/1",
            "+1/18446744073709551616",
            "+340282366920938463463374607431768211456",
            "+1/340282366920938463463374607431768211456",
        ] {
            assert_modifier_out_of_range(label);
        }
    }

    #[test]
    fn malformed_and_deferred_modifier_forms_are_parse_errors() {
        for label in [
            "",
            " ",
            "1",
            "1/3",
            "++1",
            "+1x",
            "+x%",
            "+xi",
            "-0.3",
            ">=3",
            "D6",
            "all",
            "+007",
            "+1/03",
            "+/3",
            "+1/",
            "+1/0",
            "-1/0",
            "+1/2/3",
            "+20%",
            "+1|3",
            "+9223372036854775808/",
            "+9223372036854775808/0",
            "+9223372036854775808/03",
            "+9223372036854775808/3x",
        ] {
            assert!(
                matches!(evaluate_modifier(label), Err(LabelError::Parse(_))),
                "expected modifier Parse error for {label:?}"
            );
        }
    }

    #[test]
    fn supplemental_deferred_modifier_forms_are_parse_errors() {
        for label in [
            "+1%", "-2%", "+1/3%", "-2/4%", "+1|3", "-2|4", "+1*3", "-2*4", "+1:3", "-2:4",
            "+1..3", "-2..4", "(+1)", "mod(+1)", "+1,3", "+1;3", "+1/3x", "-2/4x", "+1/3.0",
            "-2/4.0", "+1//3", "-2//4", "+/1/3", "+-1", "-+1", "+1/-3", "-2/+4",
        ] {
            assert_modifier_parse_error(label);
        }
    }

    #[test]
    fn zero_denominator_variants_are_parse_errors() {
        for label in [
            "+1/0",
            "-1/0",
            "+0/0",
            "-0/0",
            "+1/00",
            "-1/00",
            "+1/000",
            "-1/000",
            "+9223372036854775807/0",
            "-9223372036854775808/0",
        ] {
            assert_modifier_parse_error(label);
        }
    }

    #[test]
    fn malformed_denominator_shape_beats_overflow_publicly() {
        for label in [
            "+1/9223372036854775808x",
            "+1/09223372036854775808",
            "+1/9223372036854775808/2",
            "-2/9223372036854775808x",
            "-2/09223372036854775808",
        ] {
            assert_modifier_parse_error(label);
        }
    }

    #[test]
    fn modifier_parser_and_evaluator_use_modifier_ast() {
        let expr = parse_modifier(&[Token::Modifier {
            numerator: -2,
            denominator: 4,
        }])
        .expect("modifier token parses");

        assert_eq!(
            expr,
            Expr::Modifier {
                numerator: -2,
                denominator: 4
            }
        );
        assert_eq!(
            eval_modifier(&expr),
            Ok(Modifier {
                numerator: -2,
                denominator: 4
            })
        );
    }

    #[test]
    fn modifier_parser_and_evaluator_reject_wrong_shapes() {
        assert!(matches!(parse_modifier(&[]), Err(LabelError::Parse(_))));
        assert!(matches!(
            parse_modifier(&[Token::Integer(1)]),
            Err(LabelError::Parse(_))
        ));
        assert!(matches!(
            eval_modifier(&Expr::FixedRate(1)),
            Err(LabelError::Parse(_))
        ));
        assert!(matches!(
            eval_modifier(&Expr::Modifier {
                numerator: 1,
                denominator: 0,
            }),
            Err(LabelError::OutOfRange(_))
        ));
    }

    #[test]
    fn trigger_kind_derives_behave() {
        let forward = TriggerKind::Forward;
        assert_eq!(forward, forward.clone());
        assert_ne!(forward, TriggerKind::Reverse);
        assert_eq!(format!("{forward:?}"), "Forward");
    }

    #[test]
    fn trigger_labels_evaluate_to_trigger_kind() {
        assert_eq!(evaluate_trigger("*"), Ok(TriggerKind::Forward));
        assert_eq!(evaluate_trigger("!"), Ok(TriggerKind::Reverse));
        assert_eq!(evaluate_trigger(" \t*\n "), Ok(TriggerKind::Forward));
        assert_eq!(
            evaluate_trigger("\u{00A0}!\u{2003}"),
            Ok(TriggerKind::Reverse)
        );
    }

    #[test]
    fn malformed_triggers_are_parse_errors() {
        for label in [
            "", " ", "**", "!!", "!=", "*1", "1*", "x", "3", "all", "D6", ">=3", "==3", "+", "-",
            "+1", "-1", "+1/3", "20%", "1|3", "(*)",
        ] {
            assert_trigger_parse_error(label);
        }
    }

    #[test]
    fn trigger_parser_and_evaluator_use_trigger_ast() {
        let forward = parse_trigger(&[Token::Star]).expect("star token parses");
        let reverse = parse_trigger(&[Token::Bang]).expect("bang token parses");

        assert_eq!(forward, Expr::Trigger { reverse: false });
        assert_eq!(reverse, Expr::Trigger { reverse: true });
        assert_eq!(eval_trigger(&forward), Ok(TriggerKind::Forward));
        assert_eq!(eval_trigger(&reverse), Ok(TriggerKind::Reverse));
    }

    #[test]
    fn trigger_parser_and_evaluator_reject_wrong_shapes() {
        assert!(matches!(parse_trigger(&[]), Err(LabelError::Parse(_))));
        assert!(matches!(
            parse_trigger(&[Token::Integer(1)]),
            Err(LabelError::Parse(_))
        ));
        assert!(matches!(
            eval_trigger(&Expr::FixedRate(1)),
            Err(LabelError::Parse(_))
        ));
    }

    #[test]
    fn flow_rate_rejects_comparison_labels() {
        for label in ["==3", "!=3", ">=3", "<=3", ">3", "<3", "=3", "*", "!"] {
            assert!(
                matches!(eval_label(label), Err(LabelError::Parse(_))),
                "expected flow-rate Parse error for {label:?}"
            );
        }
    }

    #[test]
    fn modifier_ast_errors_if_evaluated_through_existing_paths() {
        let modifier = Expr::Modifier {
            numerator: 1,
            denominator: 2,
        };
        let mut rng = CountingRng { draws: 0 };

        assert!(matches!(
            eval(&modifier, &TestEnv, &mut rng),
            Err(LabelError::Parse(_))
        ));
        assert!(matches!(
            eval_condition(&modifier, 0),
            Err(LabelError::Parse(_))
        ));
        assert_eq!(rng.draws, 0);
    }

    #[test]
    fn trigger_ast_errors_if_evaluated_through_existing_paths() {
        let trigger = Expr::Trigger { reverse: false };
        let mut rng = CountingRng { draws: 0 };

        assert!(matches!(
            eval(&trigger, &TestEnv, &mut rng),
            Err(LabelError::Parse(_))
        ));
        assert!(matches!(
            eval_condition(&trigger, 0),
            Err(LabelError::Parse(_))
        ));
        assert!(matches!(eval_modifier(&trigger), Err(LabelError::Parse(_))));
        assert_eq!(rng.draws, 0);
    }

    struct FormulaEnv;
    impl Environment for FormulaEnv {
        fn node_value(&self, id: &str) -> Option<f64> {
            match id {
                "a" => Some(4.9),
                "b" => Some(0.0),
                _ => None,
            }
        }
        fn default_die(&self) -> Option<u32> {
            None
        }
    }

    #[test]
    fn formula_parser_and_evaluator_use_formula_ast() {
        let expr = parse_formula(&[
            Token::Variable('a'),
            Token::GreaterThan,
            Token::Integer(3),
            Token::And,
            Token::Variable('b'),
            Token::Equal,
            Token::Integer(0),
        ])
        .expect("formula tokens parse");

        assert_eq!(
            expr,
            Expr::Formula(vec![
                FormulaTerm {
                    variable: 'a',
                    op: ConditionOp::GreaterThan,
                    threshold: 3,
                },
                FormulaTerm {
                    variable: 'b',
                    op: ConditionOp::Equal,
                    threshold: 0,
                },
            ])
        );
        assert_eq!(eval_formula(&expr, &FormulaEnv), Ok(1.0));
    }

    #[test]
    fn formula_evaluation_returns_numeric_false_and_truncates() {
        assert_eq!(evaluate_formula("a>4", &FormulaEnv), Ok(0.0));
        assert_eq!(evaluate_formula("a==4", &FormulaEnv), Ok(1.0));
    }

    #[test]
    fn formula_parser_and_evaluator_reject_wrong_shapes() {
        assert!(matches!(parse_formula(&[]), Err(LabelError::Parse(_))));
        assert!(matches!(
            parse_formula(&[Token::Variable('a'), Token::GreaterThan]),
            Err(LabelError::Parse(_))
        ));
        assert!(matches!(
            parse_formula(&[
                Token::Variable('a'),
                Token::GreaterThan,
                Token::Integer(3),
                Token::Variable('b'),
                Token::Equal,
                Token::Integer(0),
            ]),
            Err(LabelError::Parse(_))
        ));
        assert!(matches!(
            eval_formula(&Expr::FixedRate(1), &FormulaEnv),
            Err(LabelError::Parse(_))
        ));
        assert!(matches!(
            evaluate_formula("c==0", &FormulaEnv),
            Err(LabelError::Parse(message)) if message.contains("'c'")
        ));
    }

    #[test]
    fn formula_ast_errors_if_evaluated_through_existing_paths() {
        let formula = Expr::Formula(vec![FormulaTerm {
            variable: 'a',
            op: ConditionOp::GreaterThan,
            threshold: 3,
        }]);
        let mut rng = CountingRng { draws: 0 };

        assert!(matches!(
            eval(&formula, &FormulaEnv, &mut rng),
            Err(LabelError::Parse(_))
        ));
        assert!(matches!(
            eval_condition(&formula, 0),
            Err(LabelError::Parse(_))
        ));
        assert!(matches!(eval_modifier(&formula), Err(LabelError::Parse(_))));
        assert!(matches!(eval_trigger(&formula), Err(LabelError::Parse(_))));
        assert_eq!(rng.draws, 0);
    }

    #[test]
    fn malformed_conditions_are_parse_errors() {
        for label in [
            "", "   ", ">", ">=", ">==3", "===3", ">=x", "==", "==3x", "3 4", "all", "D6", "2..5",
            "3-6", "+3", "-3", "20%", "*", "!", "café", "12→",
        ] {
            assert!(
                matches!(evaluate_condition(label, 3), Err(LabelError::Parse(_))),
                "expected condition Parse error for {label:?}"
            );
        }
    }

    #[test]
    fn condition_threshold_overflow_is_out_of_range() {
        assert_eq!(
            evaluate_condition("9223372036854775807", i64::MAX),
            Ok(true)
        );
        assert!(matches!(
            evaluate_condition("9223372036854775808", 0),
            Err(LabelError::OutOfRange(_))
        ));
        assert!(matches!(
            evaluate_condition(">=9223372036854775808", 0),
            Err(LabelError::OutOfRange(_))
        ));
    }
}
