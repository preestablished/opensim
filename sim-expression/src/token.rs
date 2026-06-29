//! Pure tokenizers over context-specific label strings.
//!
//! The functions in this module turn a raw label into a flat sequence of
//! `Token`s. They are the first stage of the tokenizer → AST → evaluator
//! pipeline and, like the [`ast`](crate::ast), are internal plumbing
//! (`pub(crate)`) rather than part of the frozen public surface.
//!
//! # Context-specific scope
//!
//! `tokenize` is the flow-rate tokenizer. It recognizes three flow-rate token
//! kinds: a run of ASCII digits, dice forms (`D`, `Dx`, `yD`, `yDx`), and the
//! exact lowercase keyword `all`. It still rejects comparison operators because
//! a flow-rate label is not a condition label.
//!
//! `tokenize_condition` is the activator-condition tokenizer. It recognizes
//! comparison operators and non-negative integer thresholds only. It deliberately
//! does not recognize flow-rate-only tokens such as dice or `all`.
//!
//! `tokenize_formula` is the register-formula tokenizer. It recognizes
//! single-letter variables, comparison operators, non-negative integer
//! thresholds, and the standalone lowercase keyword `and`. It deliberately does
//! not recognize flow-rate, modifier, or trigger forms.
//!
//! `tokenize_modifier` is the state-connection modifier tokenizer. It recognizes
//! exactly one signed integer or fractional modifier after trimming surrounding
//! Unicode whitespace, and deliberately rejects flow-rate and condition forms.
//!
//! `tokenize_trigger` is the state-connection trigger tokenizer. It recognizes
//! exactly one `*` forward-trigger label or one `!` reverse-trigger label after
//! trimming surrounding Unicode whitespace, and deliberately rejects flow-rate,
//! condition, and modifier forms.
//!
//! Surrounding and separating whitespace is skipped by the flow-rate and
//! condition tokenizers. The modifier tokenizer trims only surrounding
//! whitespace. The trigger tokenizer also trims only surrounding whitespace.
//! Any other character cannot begin a supported token in that tokenizer's
//! context and is rejected with [`LabelError::Parse`] rather than being
//! half-tokenized. Deferred forms (`%`, `|`, ranges, parentheses, `:`) surface
//! as parse errors here and become real tokens, one form at a time, in later
//! milestones.
//!
//! Tokenization is a pure function: it reads only its `&str` argument and holds
//! no I/O or global state. Enforcing the single-rate grammar (an empty label
//! defaulting to `1`, or rejecting more than one integer) is the parser/
//! evaluator's job, not this stage's; an empty or all-whitespace label simply
//! tokenizes to an empty token sequence.

use crate::error::LabelError;

/// A single lexical token of a label.
///
/// The enum grows additively as later grammar forms introduce their own tokens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Token {
    /// A non-negative integer literal, parsed from a run of ASCII digits.
    Integer(i64),
    /// Equality condition operator, produced by `==` or its single-`=` alias.
    Equal,
    /// Inequality condition operator, produced by `!=`.
    NotEqual,
    /// Greater-than-or-equal condition operator, produced by `>=`.
    GreaterOrEqual,
    /// Less-than-or-equal condition operator, produced by `<=`.
    LessOrEqual,
    /// Greater-than condition operator, produced by `>`.
    GreaterThan,
    /// Less-than condition operator, produced by `<`.
    LessThan,
    /// A dice flow-rate token.
    ///
    /// `count` is the number of dice to roll. `sides == None` represents a bare
    /// `D`/`yD` whose face count is resolved from `Environment::default_die`.
    Dice { count: u32, sides: Option<u32> },
    /// The exact lowercase `all` flow-rate keyword.
    All,
    /// A signed state-connection modifier.
    ///
    /// The numerator carries the sign. The denominator is always positive.
    Modifier { numerator: i64, denominator: i64 },
    /// Forward trigger label, produced by `*` in trigger context.
    Star,
    /// Reverse trigger label, produced by `!` in trigger context.
    Bang,
    /// A single-letter formula variable.
    Variable(char),
    /// Formula conjunction keyword, produced by standalone `and`.
    And,
}

/// Tokenize a flow-rate label string into its [`Token`] sequence.
///
/// Whitespace (Unicode `White_Space`, not only ASCII) is skipped wherever it
/// appears. A maximal run of ASCII digits becomes a [`Token::Integer`] unless
/// it is immediately followed by `D`, in which case it is the dice count. The
/// exact lowercase keyword `all` becomes [`Token::All`]. Any other character is
/// rejected with [`LabelError::Parse`]. A digit run whose value does not fit in
/// the supported token magnitude is rejected with [`LabelError::OutOfRange`].
///
/// The token carries the *parsed* `i64` value rather than the raw lexeme; for
/// M1's single-integer grammar that is the only thing downstream needs, so the
/// `parse`/overflow step is folded in here intentionally. A later milestone
/// whose tokens depend on their original text may revisit this.
///
/// An empty or all-whitespace input yields an empty `Vec` — the absent/empty
/// label default of `1` is applied later, by the evaluator.
pub(crate) fn tokenize(input: &str) -> Result<Vec<Token>, LabelError> {
    let mut tokens = Vec::new();
    let mut chars = input.char_indices().peekable();

    while let Some(&(start, c)) = chars.peek() {
        if c.is_whitespace() {
            chars.next();
            continue;
        }

        if c.is_ascii_digit() {
            // Consume the maximal run of ASCII digits.
            let mut end = start + c.len_utf8();
            chars.next();
            while let Some(&(i, d)) = chars.peek() {
                if d.is_ascii_digit() {
                    end = i + d.len_utf8();
                    chars.next();
                } else {
                    break;
                }
            }
            let lexeme = &input[start..end];
            if chars.peek().is_some_and(|&(_, d)| d == 'D') {
                let count = parse_u32_magnitude(lexeme, "dice count")?;
                chars.next();
                let sides = consume_optional_u32(&mut chars, input, "die face count")?;
                tokens.push(Token::Dice { count, sides });
                continue;
            }
            let value = lexeme.parse::<i64>().map_err(|_| {
                LabelError::OutOfRange(format!(
                    "integer literal '{lexeme}' does not fit in the supported range"
                ))
            })?;
            tokens.push(Token::Integer(value));
            continue;
        }

        if c == 'D' {
            chars.next();
            let sides = consume_optional_u32(&mut chars, input, "die face count")?;
            tokens.push(Token::Dice { count: 1, sides });
            continue;
        }

        if input[start..].starts_with("all") {
            let end = start + "all".len();
            let next = input[end..].chars().next();
            if next.is_none_or(char::is_whitespace) {
                for _ in 0.."all".len() {
                    chars.next();
                }
                tokens.push(Token::All);
                continue;
            }
        }

        return Err(LabelError::Parse(format!(
            "unexpected character {c:?} at byte {start}"
        )));
    }

    Ok(tokens)
}

/// Tokenize an activator condition label into its [`Token`] sequence.
///
/// This tokenizer is intentionally separate from [`tokenize`] so flow-rate
/// labels continue to reject comparison operators. Supported condition lexemes
/// are `==`, `!=`, `>=`, `<=`, `>`, `<`, `=`, and non-negative integer
/// thresholds. Whitespace (Unicode `White_Space`, not only ASCII) is skipped
/// around the operator and threshold. Empty input tokenizes to an empty
/// sequence; the condition parser reports that as a malformed condition.
pub(crate) fn tokenize_condition(input: &str) -> Result<Vec<Token>, LabelError> {
    let mut tokens = Vec::new();
    let mut chars = input.char_indices().peekable();

    while let Some(&(start, c)) = chars.peek() {
        if c.is_whitespace() {
            chars.next();
            continue;
        }

        if c.is_ascii_digit() {
            tokens.push(Token::Integer(consume_i64_integer(&mut chars, input)?));
            continue;
        }

        if let Some(token) = consume_comparison_operator(&mut chars)? {
            tokens.push(token);
            continue;
        }

        return Err(LabelError::Parse(format!(
            "unexpected character {c:?} at byte {start}"
        )));
    }

    Ok(tokens)
}

/// Tokenize a register formula label into its [`Token`] sequence.
///
/// Supported formula lexemes are single lowercase ASCII variables (`a` through
/// `z`), comparison operators, non-negative integer thresholds, and the
/// standalone lowercase keyword `and`. Whitespace (Unicode `White_Space`, not
/// only ASCII) is skipped between tokens.
pub(crate) fn tokenize_formula(input: &str) -> Result<Vec<Token>, LabelError> {
    let mut tokens = Vec::new();
    let mut chars = input.char_indices().peekable();

    while let Some(&(start, c)) = chars.peek() {
        if c.is_whitespace() {
            chars.next();
            continue;
        }

        if c.is_ascii_digit() {
            tokens.push(Token::Integer(consume_i64_integer(&mut chars, input)?));
            continue;
        }

        if c.is_ascii_lowercase() {
            let mut end = start + c.len_utf8();
            chars.next();
            while let Some(&(i, d)) = chars.peek() {
                if d.is_ascii_lowercase() {
                    end = i + d.len_utf8();
                    chars.next();
                } else {
                    break;
                }
            }

            let lexeme = &input[start..end];
            match lexeme {
                "and" => tokens.push(Token::And),
                _ if lexeme.len() == 1 => {
                    let variable = lexeme.chars().next().expect("single-byte variable");
                    tokens.push(Token::Variable(variable));
                }
                _ => {
                    return Err(LabelError::Parse(format!(
                        "unexpected identifier {lexeme:?} at byte {start}"
                    )));
                }
            }
            continue;
        }

        if let Some(token) = consume_comparison_operator(&mut chars)? {
            tokens.push(token);
            continue;
        }

        return Err(LabelError::Parse(format!(
            "unexpected character {c:?} at byte {start}"
        )));
    }

    Ok(tokens)
}

/// Tokenize a state-connection modifier label into its [`Token`] sequence.
///
/// The modifier tokenizer recognizes exactly one signed modifier after trimming
/// surrounding Unicode whitespace: `+`, `-`, `+N`, `-N`, `+N/D`, or `-N/D`.
/// Numerator magnitudes must be `0` or have no leading zeros; denominators must
/// be positive, have no leading zeros, and fit in `i64`.
pub(crate) fn tokenize_modifier(input: &str) -> Result<Vec<Token>, LabelError> {
    let label = input.trim();
    let mut chars = label.chars();
    let Some(sign) = chars.next() else {
        return Err(LabelError::Parse("expected signed modifier".to_string()));
    };
    if sign != '+' && sign != '-' {
        return Err(LabelError::Parse("expected signed modifier".to_string()));
    }

    let rest = chars.as_str();
    if rest.is_empty() {
        let numerator = if sign == '-' { -1 } else { 1 };
        return Ok(vec![Token::Modifier {
            numerator,
            denominator: 1,
        }]);
    }

    let (numerator_text, denominator_text) = match rest.split_once('/') {
        Some((numerator, denominator)) => (numerator, Some(denominator)),
        None => (rest, None),
    };
    if denominator_text.is_some_and(|denominator| denominator.contains('/')) {
        return Err(LabelError::Parse(
            "expected at most one modifier denominator".to_string(),
        ));
    }

    validate_modifier_magnitude(numerator_text, true)?;
    if let Some(denominator) = denominator_text {
        validate_modifier_magnitude(denominator, false)?;
    }

    let numerator = parse_modifier_numerator(sign, numerator_text)?;
    let denominator = match denominator_text {
        Some(denominator) => parse_modifier_denominator(denominator)?,
        None => 1,
    };

    Ok(vec![Token::Modifier {
        numerator,
        denominator,
    }])
}

/// Tokenize a state-connection trigger label into its [`Token`] sequence.
///
/// The trigger tokenizer recognizes exactly one trigger marker after trimming
/// surrounding Unicode whitespace: `*` for a forward trigger, or `!` for a
/// reverse trigger. Every other label is malformed in trigger context.
pub(crate) fn tokenize_trigger(input: &str) -> Result<Vec<Token>, LabelError> {
    match input.trim() {
        "*" => Ok(vec![Token::Star]),
        "!" => Ok(vec![Token::Bang]),
        _ => Err(LabelError::Parse("expected trigger label".to_string())),
    }
}

fn consume_optional_u32(
    chars: &mut std::iter::Peekable<std::str::CharIndices<'_>>,
    input: &str,
    context: &str,
) -> Result<Option<u32>, LabelError> {
    let Some(&(start, c)) = chars.peek() else {
        return Ok(None);
    };
    if !c.is_ascii_digit() {
        return Ok(None);
    }

    let mut end = start + c.len_utf8();
    chars.next();
    while let Some(&(i, d)) = chars.peek() {
        if d.is_ascii_digit() {
            end = i + d.len_utf8();
            chars.next();
        } else {
            break;
        }
    }

    parse_u32_magnitude(&input[start..end], context).map(Some)
}

fn consume_i64_integer(
    chars: &mut std::iter::Peekable<std::str::CharIndices<'_>>,
    input: &str,
) -> Result<i64, LabelError> {
    let Some(&(start, c)) = chars.peek() else {
        return Err(LabelError::Parse("expected integer literal".to_string()));
    };
    debug_assert!(c.is_ascii_digit());

    let mut end = start + c.len_utf8();
    chars.next();
    while let Some(&(i, d)) = chars.peek() {
        if d.is_ascii_digit() {
            end = i + d.len_utf8();
            chars.next();
        } else {
            break;
        }
    }

    let lexeme = &input[start..end];
    lexeme.parse::<i64>().map_err(|_| {
        LabelError::OutOfRange(format!(
            "integer literal '{lexeme}' does not fit in the supported range"
        ))
    })
}

fn consume_comparison_operator(
    chars: &mut std::iter::Peekable<std::str::CharIndices<'_>>,
) -> Result<Option<Token>, LabelError> {
    let Some(&(start, c)) = chars.peek() else {
        return Ok(None);
    };

    let token = match c {
        '=' => {
            chars.next();
            if chars.peek().is_some_and(|&(_, d)| d == '=') {
                chars.next();
            }
            Token::Equal
        }
        '!' => {
            chars.next();
            if chars.peek().is_some_and(|&(_, d)| d == '=') {
                chars.next();
                Token::NotEqual
            } else {
                return Err(LabelError::Parse(format!(
                    "expected '=' after '!' at byte {start}"
                )));
            }
        }
        '>' => {
            chars.next();
            if chars.peek().is_some_and(|&(_, d)| d == '=') {
                chars.next();
                Token::GreaterOrEqual
            } else {
                Token::GreaterThan
            }
        }
        '<' => {
            chars.next();
            if chars.peek().is_some_and(|&(_, d)| d == '=') {
                chars.next();
                Token::LessOrEqual
            } else {
                Token::LessThan
            }
        }
        _ => return Ok(None),
    };

    Ok(Some(token))
}

fn parse_u32_magnitude(lexeme: &str, context: &str) -> Result<u32, LabelError> {
    lexeme.parse::<u32>().map_err(|_| {
        LabelError::OutOfRange(format!(
            "{context} '{lexeme}' does not fit in the supported range"
        ))
    })
}

fn parse_modifier_numerator(sign: char, lexeme: &str) -> Result<i64, LabelError> {
    let value = lexeme.parse::<u128>().map_err(|_| {
        LabelError::OutOfRange(format!(
            "modifier numerator '{lexeme}' does not fit in the supported range"
        ))
    })?;

    if sign == '-' {
        let max = (i64::MAX as u128) + 1;
        if value > max {
            return Err(LabelError::OutOfRange(format!(
                "modifier numerator '-{lexeme}' does not fit in the supported range"
            )));
        }
        if value == max {
            Ok(i64::MIN)
        } else {
            Ok(-(value as i64))
        }
    } else {
        if value > i64::MAX as u128 {
            return Err(LabelError::OutOfRange(format!(
                "modifier numerator '+{lexeme}' does not fit in the supported range"
            )));
        }
        Ok(value as i64)
    }
}

fn parse_modifier_denominator(lexeme: &str) -> Result<i64, LabelError> {
    let value = lexeme.parse::<u128>().map_err(|_| {
        LabelError::OutOfRange(format!(
            "modifier denominator '{lexeme}' does not fit in the supported range"
        ))
    })?;
    if value > i64::MAX as u128 {
        return Err(LabelError::OutOfRange(format!(
            "modifier denominator '{lexeme}' does not fit in the supported range"
        )));
    }
    Ok(value as i64)
}

fn validate_modifier_magnitude(lexeme: &str, allow_zero: bool) -> Result<(), LabelError> {
    if lexeme.is_empty() || !lexeme.chars().all(|c| c.is_ascii_digit()) {
        return Err(LabelError::Parse(
            "expected modifier magnitude digits".to_string(),
        ));
    }

    if lexeme == "0" {
        return if allow_zero {
            Ok(())
        } else {
            Err(LabelError::Parse(
                "modifier denominator must be positive".to_string(),
            ))
        };
    }

    if lexeme.starts_with('0') {
        return Err(LabelError::Parse(
            "modifier magnitude must not have leading zeros".to_string(),
        ));
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokenizes_a_plain_integer() {
        assert_eq!(tokenize("13"), Ok(vec![Token::Integer(13)]));
        assert_eq!(tokenize("0"), Ok(vec![Token::Integer(0)]));
    }

    #[test]
    fn tokenizes_exact_lowercase_all_keyword() {
        assert_eq!(tokenize("all"), Ok(vec![Token::All]));
        assert_eq!(tokenize(" all "), Ok(vec![Token::All]));
    }

    #[test]
    fn tokenizes_dice_forms() {
        assert_eq!(
            tokenize("D"),
            Ok(vec![Token::Dice {
                count: 1,
                sides: None
            }])
        );
        assert_eq!(
            tokenize("D6"),
            Ok(vec![Token::Dice {
                count: 1,
                sides: Some(6)
            }])
        );
        assert_eq!(
            tokenize("2D6"),
            Ok(vec![Token::Dice {
                count: 2,
                sides: Some(6)
            }])
        );
        assert_eq!(
            tokenize("2D"),
            Ok(vec![Token::Dice {
                count: 2,
                sides: None
            }])
        );
    }

    #[test]
    fn skips_surrounding_whitespace() {
        assert_eq!(tokenize("   7  "), Ok(vec![Token::Integer(7)]));
        assert_eq!(tokenize("\t42\n"), Ok(vec![Token::Integer(42)]));
    }

    #[test]
    fn empty_or_whitespace_only_yields_no_tokens() {
        assert_eq!(tokenize(""), Ok(vec![]));
        assert_eq!(tokenize("    "), Ok(vec![]));
    }

    #[test]
    fn separated_integers_each_tokenize() {
        // The single-rate grammar (rejecting more than one integer) is enforced
        // later by the parser; the lexer just yields both tokens.
        assert_eq!(
            tokenize("1 2"),
            Ok(vec![Token::Integer(1), Token::Integer(2)])
        );
    }

    #[test]
    fn separated_all_and_integer_each_tokenize() {
        // The single-rate grammar is enforced by the parser; the lexer yields
        // each standalone token.
        assert_eq!(tokenize("all 1"), Ok(vec![Token::All, Token::Integer(1)]));
        assert_eq!(tokenize("1 all"), Ok(vec![Token::Integer(1), Token::All]));
        assert_eq!(tokenize("all all"), Ok(vec![Token::All, Token::All]));
    }

    #[test]
    fn rejects_trailing_garbage_with_parse_error() {
        assert!(matches!(tokenize("12x"), Err(LabelError::Parse(_))));
    }

    #[test]
    fn rejects_non_exact_all_forms_with_parse_error() {
        for bad in ["All", "ALL", "allx", "xall", "all_x"] {
            assert!(
                matches!(tokenize(bad), Err(LabelError::Parse(_))),
                "expected Parse error for {bad:?}"
            );
        }
    }

    #[test]
    fn rejects_deferred_forms_with_parse_error() {
        // Percentages, intervals, multipliers, signs, comparisons, etc.
        for bad in ["20%", "1|3", "2*x", "-3", "a>3", "(1)", "1:2"] {
            assert!(
                matches!(tokenize(bad), Err(LabelError::Parse(_))),
                "expected Parse error for {bad:?}"
            );
        }
    }

    #[test]
    fn flow_rate_tokenizer_rejects_modifier_like_forms_with_parse_error() {
        for bad in [
            "+", "-", "+1", "-1", "+1/3", "-2/4", "1/3", "++1", "+1x", "+x%", "+xi", "-0.3", ">=3",
            "*", "!",
        ] {
            assert!(
                matches!(tokenize(bad), Err(LabelError::Parse(_))),
                "expected Parse error for {bad:?}"
            );
        }
    }

    #[test]
    fn rejects_overflowing_integer_with_out_of_range() {
        let huge = "99999999999999999999999999";
        assert!(matches!(tokenize(huge), Err(LabelError::OutOfRange(_))));
    }

    #[test]
    fn i64_max_parses_and_one_past_overflows() {
        // Pin the exact overflow seam, not just "far past it".
        assert_eq!(
            tokenize("9223372036854775807"),
            Ok(vec![Token::Integer(i64::MAX)])
        );
        assert!(matches!(
            tokenize("9223372036854775808"),
            Err(LabelError::OutOfRange(_))
        ));
    }

    #[test]
    fn overflowing_dice_magnitudes_are_out_of_range() {
        assert!(matches!(
            tokenize("4294967296D6"),
            Err(LabelError::OutOfRange(_))
        ));
        assert!(matches!(
            tokenize("D4294967296"),
            Err(LabelError::OutOfRange(_))
        ));
    }

    #[test]
    fn long_all_zero_run_is_value_zero_not_overflow() {
        // The overflow guard is value-based, not length-based.
        assert_eq!(tokenize(&"0".repeat(40)), Ok(vec![Token::Integer(0)]));
    }

    #[test]
    fn leading_zeros_are_accepted() {
        assert_eq!(tokenize("007"), Ok(vec![Token::Integer(7)]));
        assert_eq!(tokenize("000"), Ok(vec![Token::Integer(0)]));
    }

    #[test]
    fn digit_run_then_multibyte_is_parse_error_not_panic() {
        // Exercises the digit-run break path with a multi-byte terminator: the
        // start..end slice must stay on a char boundary.
        assert!(matches!(tokenize("12→"), Err(LabelError::Parse(_))));
    }

    #[test]
    fn does_not_panic_on_non_ascii() {
        // Multi-byte UTF-8 must not cause a byte-index panic; it is a Parse error.
        assert!(matches!(tokenize("café"), Err(LabelError::Parse(_))));
        assert!(matches!(tokenize("→"), Err(LabelError::Parse(_))));
    }

    #[test]
    fn tokenizes_condition_operator_forms() {
        assert_eq!(
            tokenize_condition("==3"),
            Ok(vec![Token::Equal, Token::Integer(3)])
        );
        assert_eq!(
            tokenize_condition("=3"),
            Ok(vec![Token::Equal, Token::Integer(3)])
        );
        assert_eq!(
            tokenize_condition("!=3"),
            Ok(vec![Token::NotEqual, Token::Integer(3)])
        );
        assert_eq!(
            tokenize_condition(">=3"),
            Ok(vec![Token::GreaterOrEqual, Token::Integer(3)])
        );
        assert_eq!(
            tokenize_condition("<=3"),
            Ok(vec![Token::LessOrEqual, Token::Integer(3)])
        );
        assert_eq!(
            tokenize_condition(">3"),
            Ok(vec![Token::GreaterThan, Token::Integer(3)])
        );
        assert_eq!(
            tokenize_condition("<3"),
            Ok(vec![Token::LessThan, Token::Integer(3)])
        );
        assert_eq!(tokenize_condition("3"), Ok(vec![Token::Integer(3)]));
    }

    #[test]
    fn tokenizes_formula_terms_and_conjunctions() {
        assert_eq!(
            tokenize_formula("a>3 and b==0"),
            Ok(vec![
                Token::Variable('a'),
                Token::GreaterThan,
                Token::Integer(3),
                Token::And,
                Token::Variable('b'),
                Token::Equal,
                Token::Integer(0),
            ])
        );
        assert_eq!(
            tokenize_formula("z = 10"),
            Ok(vec![Token::Variable('z'), Token::Equal, Token::Integer(10)])
        );
    }

    #[test]
    fn formula_tokenizer_requires_standalone_and_and_single_letter_variables() {
        for bad in ["a>3andb==0", "ab>3", "andb==0", "a>3 or b==0"] {
            assert!(
                matches!(tokenize_formula(bad), Err(LabelError::Parse(_))),
                "expected formula Parse error for {bad:?}"
            );
        }
    }

    #[test]
    fn formula_tokenizer_rejects_other_context_forms() {
        for bad in ["D6", "all", "+1", "*", "!"] {
            assert!(
                matches!(tokenize_formula(bad), Err(LabelError::Parse(_))),
                "expected formula Parse error for {bad:?}"
            );
        }
    }

    #[test]
    fn condition_tokenizer_skips_whitespace_around_operator_and_threshold() {
        assert_eq!(
            tokenize_condition(" \t>= \n 3  "),
            Ok(vec![Token::GreaterOrEqual, Token::Integer(3)])
        );
        assert_eq!(tokenize_condition("  3  "), Ok(vec![Token::Integer(3)]));
    }

    #[test]
    fn condition_tokenizer_rejects_deferred_and_flow_rate_forms() {
        for bad in [
            "D6", "all", "+", "-", "+1", "-1", "+3", "-3", "+1/3", "-2/4", "1/3", "++1", "+1x",
            "+x%", "+xi", "-0.3", "20%", "2..5", "3-6", "*", "!", "café", "→",
        ] {
            assert!(
                matches!(tokenize_condition(bad), Err(LabelError::Parse(_))),
                "expected Parse error for {bad:?}"
            );
        }
    }

    #[test]
    fn condition_tokenizer_overflow_is_out_of_range() {
        assert!(matches!(
            tokenize_condition("9223372036854775808"),
            Err(LabelError::OutOfRange(_))
        ));
    }

    #[test]
    fn tokenizes_sign_only_modifiers() {
        assert_eq!(
            tokenize_modifier("+"),
            Ok(vec![Token::Modifier {
                numerator: 1,
                denominator: 1
            }])
        );
        assert_eq!(
            tokenize_modifier("-"),
            Ok(vec![Token::Modifier {
                numerator: -1,
                denominator: 1
            }])
        );
    }

    #[test]
    fn tokenizes_integer_and_fractional_modifiers() {
        assert_eq!(
            tokenize_modifier("+0"),
            Ok(vec![Token::Modifier {
                numerator: 0,
                denominator: 1
            }])
        );
        assert_eq!(
            tokenize_modifier("-0"),
            Ok(vec![Token::Modifier {
                numerator: 0,
                denominator: 1
            }])
        );
        assert_eq!(
            tokenize_modifier("+12"),
            Ok(vec![Token::Modifier {
                numerator: 12,
                denominator: 1
            }])
        );
        assert_eq!(
            tokenize_modifier("-12"),
            Ok(vec![Token::Modifier {
                numerator: -12,
                denominator: 1
            }])
        );
        assert_eq!(
            tokenize_modifier("+1/3"),
            Ok(vec![Token::Modifier {
                numerator: 1,
                denominator: 3
            }])
        );
        assert_eq!(
            tokenize_modifier("-2/4"),
            Ok(vec![Token::Modifier {
                numerator: -2,
                denominator: 4
            }])
        );
        assert_eq!(
            tokenize_modifier("-0/7"),
            Ok(vec![Token::Modifier {
                numerator: 0,
                denominator: 7
            }])
        );
    }

    #[test]
    fn modifier_numeric_boundaries_are_value_checked() {
        assert_eq!(
            tokenize_modifier("+9223372036854775807"),
            Ok(vec![Token::Modifier {
                numerator: i64::MAX,
                denominator: 1
            }])
        );
        assert_eq!(
            tokenize_modifier("-9223372036854775808"),
            Ok(vec![Token::Modifier {
                numerator: i64::MIN,
                denominator: 1
            }])
        );
        assert_eq!(
            tokenize_modifier("+1/9223372036854775807"),
            Ok(vec![Token::Modifier {
                numerator: 1,
                denominator: i64::MAX
            }])
        );
    }

    #[test]
    fn modifier_tokenizer_trims_only_surrounding_whitespace() {
        assert_eq!(
            tokenize_modifier(" \t+1/3\n "),
            Ok(vec![Token::Modifier {
                numerator: 1,
                denominator: 3
            }])
        );
        assert_eq!(
            tokenize_modifier("\u{00A0}-2\u{00A0}"),
            Ok(vec![Token::Modifier {
                numerator: -2,
                denominator: 1
            }])
        );

        for bad in ["+ 1", "+1 /3", "+1/ 3"] {
            assert!(
                matches!(tokenize_modifier(bad), Err(LabelError::Parse(_))),
                "expected Parse error for {bad:?}"
            );
        }
    }

    #[test]
    fn modifier_tokenizer_accepts_unicode_surrounding_whitespace() {
        for (label, expected) in [
            (
                "\u{2003}+1/3\u{2029}",
                Token::Modifier {
                    numerator: 1,
                    denominator: 3,
                },
            ),
            (
                "\u{3000}-2/4\u{00A0}",
                Token::Modifier {
                    numerator: -2,
                    denominator: 4,
                },
            ),
        ] {
            assert_eq!(
                tokenize_modifier(label),
                Ok(vec![expected]),
                "expected surrounding Unicode whitespace to trim for {label:?}"
            );
        }
    }

    #[test]
    fn modifier_tokenizer_rejects_internal_unicode_whitespace() {
        for bad in [
            "+\u{00A0}1",
            "+1\u{2009}/3",
            "+1/\u{2003}3",
            "-2/\u{2028}4",
            "-2\u{3000}/4",
            "+1/3\u{00A0}x",
        ] {
            assert!(
                matches!(tokenize_modifier(bad), Err(LabelError::Parse(_))),
                "expected Parse error for internal Unicode whitespace in {bad:?}"
            );
        }
    }

    #[test]
    fn modifier_leading_zero_rules_diverge_from_flow_rate_integers() {
        assert_eq!(tokenize("007"), Ok(vec![Token::Integer(7)]));
        assert_eq!(tokenize("000"), Ok(vec![Token::Integer(0)]));

        for bad in [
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
            assert!(
                matches!(tokenize_modifier(bad), Err(LabelError::Parse(_))),
                "expected modifier Parse error for leading-zero form {bad:?}"
            );
        }
    }

    #[test]
    fn modifier_tokenizer_rejects_malformed_forms_with_parse_error() {
        for bad in [
            "", " ", "1", "1/3", "++1", "+1x", "+x%", "+xi", "-0.3", ">=3", "D6", "all", "+007",
            "+1/03", "+/3", "+1/", "+1/0", "-1/0", "+1/2/3", "+20%", "+1|3",
        ] {
            assert!(
                matches!(tokenize_modifier(bad), Err(LabelError::Parse(_))),
                "expected Parse error for {bad:?}"
            );
        }
    }

    #[test]
    fn modifier_tokenizer_rejects_supplemental_deferred_forms_with_parse_error() {
        for bad in [
            "+1%", "-2%", "+1/3%", "-2/4%", "+1|3", "-2|4", "+1*3", "-2*4", "+1:3", "-2:4",
            "+1..3", "-2..4", "(+1)", "mod(+1)", "+1,3", "+1;3", "+1/3x", "-2/4x", "+1/3.0",
            "-2/4.0", "+1//3", "-2//4", "+/1/3", "+-1", "-+1", "+1/-3", "-2/+4",
        ] {
            assert!(
                matches!(tokenize_modifier(bad), Err(LabelError::Parse(_))),
                "expected Parse error for deferred modifier form {bad:?}"
            );
        }
    }

    #[test]
    fn modifier_tokenizer_rejects_zero_denominator_variants_with_parse_error() {
        for bad in [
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
            assert!(
                matches!(tokenize_modifier(bad), Err(LabelError::Parse(_))),
                "expected Parse error for zero denominator form {bad:?}"
            );
        }
    }

    #[test]
    fn modifier_tokenizer_rejects_overflow_with_out_of_range() {
        for bad in [
            "+9223372036854775808",
            "-9223372036854775809",
            "+1/9223372036854775808",
            "+99999999999999999999999999",
            "+1/99999999999999999999999999",
        ] {
            assert!(
                matches!(tokenize_modifier(bad), Err(LabelError::OutOfRange(_))),
                "expected OutOfRange error for {bad:?}"
            );
        }
    }

    #[test]
    fn modifier_tokenizer_pins_additional_overflow_boundaries() {
        assert_eq!(
            tokenize_modifier("-9223372036854775808/1"),
            Ok(vec![Token::Modifier {
                numerator: i64::MIN,
                denominator: 1
            }])
        );
        assert_eq!(
            tokenize_modifier("-9223372036854775808/9223372036854775807"),
            Ok(vec![Token::Modifier {
                numerator: i64::MIN,
                denominator: i64::MAX
            }])
        );

        for bad in [
            "+18446744073709551616",
            "-18446744073709551616",
            "+9223372036854775808/1",
            "-9223372036854775809/1",
            "+1/18446744073709551616",
            "+340282366920938463463374607431768211456",
            "+1/340282366920938463463374607431768211456",
        ] {
            assert!(
                matches!(tokenize_modifier(bad), Err(LabelError::OutOfRange(_))),
                "expected OutOfRange error for overflow boundary {bad:?}"
            );
        }
    }

    #[test]
    fn malformed_modifier_shape_takes_parse_precedence_over_overflow() {
        for bad in [
            "+9223372036854775808/",
            "+9223372036854775808/0",
            "+9223372036854775808/03",
            "+9223372036854775808/3x",
        ] {
            assert!(
                matches!(tokenize_modifier(bad), Err(LabelError::Parse(_))),
                "expected Parse error for {bad:?}"
            );
        }
    }

    #[test]
    fn malformed_denominator_shape_takes_parse_precedence_over_overflow() {
        for bad in [
            "+1/9223372036854775808x",
            "+1/09223372036854775808",
            "+1/9223372036854775808/2",
            "-2/9223372036854775808x",
            "-2/09223372036854775808",
        ] {
            assert!(
                matches!(tokenize_modifier(bad), Err(LabelError::Parse(_))),
                "expected Parse error before denominator overflow for {bad:?}"
            );
        }
    }

    #[test]
    fn tokenizes_trigger_markers() {
        assert_eq!(tokenize_trigger("*"), Ok(vec![Token::Star]));
        assert_eq!(tokenize_trigger("!"), Ok(vec![Token::Bang]));
        assert_eq!(tokenize_trigger(" \t*\n "), Ok(vec![Token::Star]));
        assert_eq!(tokenize_trigger("\u{00A0}!\u{2003}"), Ok(vec![Token::Bang]));
    }

    #[test]
    fn trigger_tokenizer_rejects_other_contexts_and_malformed_forms() {
        for bad in [
            "", " ", "**", "!!", "!=", "*1", "1*", "x", "3", "all", "D6", ">=3", "==3", "+", "-",
            "+1", "-1", "+1/3", "20%", "1|3", "(*)",
        ] {
            assert!(
                matches!(tokenize_trigger(bad), Err(LabelError::Parse(_))),
                "expected trigger Parse error for {bad:?}"
            );
        }
    }
}
