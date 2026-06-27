//! Pure tokenizer over the label string.
//!
//! `tokenize` turns a raw label into a flat sequence of `Token`s. It is the
//! first stage of the tokenizer → AST → evaluator pipeline and, like the
//! [`ast`](crate::ast), is internal plumbing (`pub(crate)`) rather than part of
//! the frozen public surface.
//!
//! # Milestone 1 scope
//!
//! The current tokenizer recognizes three flow-rate token kinds: a run of
//! ASCII digits, dice forms (`D`, `Dx`, `yD`, `yDx`), and the exact lowercase
//! keyword `all`. Surrounding and separating whitespace is skipped. Any other
//! character cannot begin a supported token and is rejected with
//! [`LabelError::Parse`] rather than being half-tokenized: no tokens are
//! pre-authored for other deferred forms (`%`, `|`, `*`, `+`/`-`, comparisons,
//! parentheses, `:`). Those forms surface as parse errors here and become real
//! tokens, one form at a time, in later milestones.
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
    /// A dice flow-rate token.
    ///
    /// `count` is the number of dice to roll. `sides == None` represents a bare
    /// `D`/`yD` whose face count is resolved from `Environment::default_die`.
    Dice { count: u32, sides: Option<u32> },
    /// The exact lowercase `all` flow-rate keyword.
    All,
}

/// Tokenize a label string into its [`Token`] sequence.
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

fn parse_u32_magnitude(lexeme: &str, context: &str) -> Result<u32, LabelError> {
    lexeme.parse::<u32>().map_err(|_| {
        LabelError::OutOfRange(format!(
            "{context} '{lexeme}' does not fit in the supported range"
        ))
    })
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
}
