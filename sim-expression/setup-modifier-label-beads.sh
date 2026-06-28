#!/bin/bash
# Project: sim-expression
# Change: Add modifier-label grammar
# Generated: 2026-06-28

set -e

if [ ! -d ".beads" ]; then
    bd init
fi

echo "Creating sim-expression modifier-label change beads..."

EPIC=$(bd create "Epic: Add modifier-label grammar to sim-expression" \
  -t epic \
  -p 0 \
  -l epic,modifier-label,grammar \
  --description "Add a frozen public evaluate_modifier(label: &str) -> Result<Modifier, LabelError> entry point. It parses signed integer and signed fractional modifier labels into Modifier { numerator, denominator } and leaves M * delta_state application semantics to downstream callers." \
  --silent)
bd update "$EPIC" --status in_progress

ANALYZE=$(bd create "Analyze current tokenizer, AST, evaluator, docs, and tests before modifier work" \
  -p 0 \
  -l analysis \
  --parent "$EPIC" \
  --description "Produce a durable analysis artifact before implementation. Review docs/specs and docs/adr if present, plus src/token.rs, src/ast.rs, src/eval.rs, src/lib.rs, src/error.rs, tests/flow_rate.rs, and tests/condition.rs. Current local docs/specs and docs/adr are absent; docs/handoff/all-flow-rate.md is the only current handoff doc. Create docs/handoff/modifier-label-implementation-notes.md capturing the frozen public seams, tokenizer/API risks, whitespace and leading-zero decisions, Parse vs OutOfRange discipline, and existing plus/minus/slash rejection behavior that later beads must preserve." \
  --acceptance "docs/handoff/modifier-label-implementation-notes.md exists and summarizes current seams and risks; it explicitly notes that evaluate_flow_rate and evaluate_condition signatures/behavior are frozen; cargo test passes or the bead notes record why tests were not run." \
  --silent)

CHARACTERIZATION=$(bd create "Add characterization tests for existing APIs rejecting modifier-like forms" \
  -p 0 \
  -l prep,testing \
  --parent "$EPIC" \
  --description "Before implementation, add characterization tests for existing public APIs rejecting modifier-like forms. Extend tests/flow_rate.rs and tests/condition.rs, or existing unit tests where more appropriate, to prove evaluate_flow_rate, evaluate_condition, tokenize, and tokenize_condition keep their current behavior for plus/minus/slash/deferred forms. Cover labels such as +, -, +1, -1, +1/3, -2/4, 1/3, ++1, +1x, +x%, +xi, -0.3, >=3, D6, and all. Expected failures are LabelError::Parse except existing overflow cases. Do not introduce evaluate_modifier in this bead." \
  --acceptance "Existing APIs have regression coverage for modifier-like forms before implementation; evaluate_modifier is not introduced; cargo fmt --check and cargo test pass." \
  --silent)
bd dep add "$CHARACTERIZATION" "$ANALYZE"

TOKENIZER=$(bd create "Implement tokenize_modifier in src/token.rs with strict signed modifier grammar" \
  -p 0 \
  -l impl,grammar \
  --parent "$EPIC" \
  --description "Implement additive tokenize_modifier support in src/token.rs without changing tokenize or tokenize_condition behavior. Add an explicit internal token contract: Token::Modifier { numerator: i64, denominator: i64 }. Recognize exactly ^[+-]((0|[1-9][0-9]*)(/[1-9][0-9]*)?)?$ after trimming surrounding Unicode whitespace. + maps to numerator 1 denominator 1; - maps to -1/1; -0 normalizes to 0/1. Accept +9223372036854775807, -9223372036854775808, and denominator 9223372036854775807; reject +9223372036854775808 and denominator 9223372036854775808 as LabelError::OutOfRange. Reject internal whitespace, unsigned forms, leading-zero magnitudes such as +007 and +1/03, missing fraction sides such as +/3 and +1/, zero denominator such as +1/0 and -1/0, deferred percentage/interval/decimal forms, condition forms, flow-rate forms, and trailing junk as LabelError::Parse. Include focused tokenizer unit tests in this bead." \
  --acceptance "src/token.rs defines Token::Modifier and pub(crate) tokenize_modifier; tokenizer unit tests cover accepted forms, rejected forms, leading-zero rules, whitespace, zero denominator, and numeric boundaries; existing tokenize and tokenize_condition tests still pass; cargo fmt --check and cargo test pass." \
  --silent)
bd dep add "$TOKENIZER" "$CHARACTERIZATION"

AST=$(bd create "Add Expr::Modifier variant and AST documentation/tests" \
  -p 1 \
  -l impl,ast \
  --parent "$EPIC" \
  --description "Add Expr::Modifier { numerator: i64, denominator: i64 } to src/ast.rs as an internal additive variant and keep the crate compiling in the same Ralph iteration. Update AST module docs so modifiers are no longer listed only as a future form. Extend AST derive tests to cover Modifier equality and Debug output. Update exhaustive matches in src/eval.rs only as needed to preserve existing flow-rate/condition behavior, returning LabelError::Parse if an Expr::Modifier is accidentally evaluated through the wrong existing path. Do not expose Expr publicly and do not implement evaluate_modifier here." \
  --acceptance "Expr::Modifier exists with derive coverage; existing evaluate_flow_rate and evaluate_condition behavior is unchanged; exhaustive matches compile; cargo fmt --check and cargo test pass." \
  --silent)
bd dep add "$AST" "$CHARACTERIZATION"

EVAL=$(bd create "Add Modifier type, parse_modifier, eval_modifier, and evaluate_modifier in src/eval.rs" \
  -p 0 \
  -l impl,api \
  --parent "$EPIC" \
  --description "In src/eval.rs, add public #[derive(Debug, Clone, Copy, PartialEq, Eq)] Modifier { pub numerator: i64, pub denominator: i64 } with documented invariant denominator >= 1. Add pub fn evaluate_modifier(label: &str) -> Result<Modifier, LabelError> with no Environment and no Rng parameters. Wire tokenize_modifier -> parse_modifier -> eval_modifier through Expr::Modifier. Ensure + maps to 1/1, - maps to -1/1, -0 maps to 0/1, signed integers map to signed n/1, signed fractions map to signed a/b, -9223372036854775808 is accepted as i64::MIN, positive numerator overflow and denominator overflow return OutOfRange, and malformed/deferred forms return Parse. Include core eval unit tests in this bead. Preserve public signatures and behavior for evaluate_flow_rate and evaluate_condition." \
  --acceptance "Modifier and evaluate_modifier exist in src/eval.rs with docs and core unit tests; evaluate_modifier has no env/rng parameters; accepted values and numeric boundaries are covered; existing public entry points are unchanged; cargo fmt --check and cargo test pass." \
  --silent)
bd dep add "$EVAL" "$TOKENIZER"
bd dep add "$EVAL" "$AST"

UNIT_TESTS=$(bd create "Add supplemental modifier edge-case unit tests in src/token.rs and src/eval.rs" \
  -p 0 \
  -l testing \
  --parent "$EPIC" \
  --description "Add supplemental unit coverage after the core tokenizer and evaluator implementations. Focus on exhaustive malformed/deferred labels, Unicode surrounding whitespace, internal whitespace rejection, no-leading-zero divergence from flow-rate integers, fractional anchors -2/4 and +1/3, zero denominator variants, and overflow details not already covered in the implementation beads. Avoid duplicating the happy-path/core boundary tests already added in the tokenizer and evaluator implementation beads unless needed to clarify a regression." \
  --acceptance "Supplemental unit tests increase edge-case coverage without duplicating the implementation beads unnecessarily; all modifier Parse vs OutOfRange expectations are pinned; cargo fmt --check and cargo test pass." \
  --silent)
bd dep add "$UNIT_TESTS" "$EVAL"

PUBLIC_EXPORTS=$(bd create "Re-export evaluate_modifier and Modifier and update public crate docs" \
  -p 1 \
  -l docs,api \
  --parent "$EPIC" \
  --description "Update src/lib.rs to re-export evaluate_modifier and Modifier. Update crate-level and eval module docs to describe the third frozen public entry point alongside evaluate_flow_rate and evaluate_condition. Include a concise example for evaluate_modifier and explicitly state sim-expression only parses numerator/denominator; downstream sim-engine applies modifier semantics." \
  --acceptance "evaluate_modifier and Modifier are publicly re-exported; crate and eval docs mention all three frozen entry points; docs include a parsed-only modifier example; RUSTDOCFLAGS='-D warnings' cargo doc --no-deps passes." \
  --silent)
bd dep add "$PUBLIC_EXPORTS" "$EVAL"

INTEGRATION_TESTS=$(bd create "Add public evaluate_modifier integration tests and compatibility regressions" \
  -p 0 \
  -l testing,integration \
  --parent "$EPIC" \
  --description "Add tests/modifier.rs or equivalent public integration coverage for evaluate_modifier through the sim_expression public API. Cover valid +, -, +7, -7, +0, -0, +2/3, -2/4, +1/3, +9223372036854775807, -9223372036854775808, and +1/9223372036854775807. Cover Parse rejections for empty/whitespace-only labels, unsigned 3 and 1/3, +007, +1/03, + 1, +1 /3, +1/ 3, +1/0, +/3, +1/, ++1, +1x, +x%, +xi, -0.3, >=3, D6, and all. Cover OutOfRange for +9223372036854775808 and denominator 9223372036854775808. Do not duplicate compatibility regressions already added in the characterization bead unless a public API gap remains." \
  --acceptance "Public integration tests cover evaluate_modifier accepted, Parse, and OutOfRange cases including numeric boundaries; compatibility tests from the characterization bead remain passing; cargo fmt --check and cargo test pass." \
  --silent)
bd dep add "$INTEGRATION_TESTS" "$PUBLIC_EXPORTS"
bd dep add "$INTEGRATION_TESTS" "$UNIT_TESTS"

HANDOFF_DOC=$(bd create "Add minimal downstream handoff notes for sim-engine modifier consumers" \
  -p 2 \
  -l docs,handoff \
  --parent "$EPIC" \
  --description "Add or update docs/handoff with a small modifier-label API note for downstream sim-engine work. Document evaluate_modifier's exact accepted grammar, Modifier numerator/denominator invariant, examples, numeric boundary decisions, and the boundary that sim-expression does not apply M * delta_state, rounding, anchoring, latency, or pool/connection semantics. Do not edit sim-engine from this repo." \
  --acceptance "A docs/handoff modifier note exists and references the final public API and parsed-only semantics; it does not prescribe engine implementation beyond consumer responsibilities; cargo test still passes." \
  --silent)
bd dep add "$HANDOFF_DOC" "$PUBLIC_EXPORTS"

FINAL_GATES=$(bd create "Run final modifier-label quality gates and record results" \
  -p 0 \
  -l testing,validation \
  --parent "$EPIC" \
  --description "Run final modifier-label quality gates and record results in this bead's notes. This bead is validation-only except for mechanical formatting or rustdoc warning fixes. If any behavioral or design failure appears, create a concrete follow-up bead and make this validation bead depend on it instead of broadening this task into a repair branch. Verify evaluate_flow_rate, evaluate_condition, tokenize, and tokenize_condition behavior remains unchanged except for added tests, and evaluate_modifier satisfies the new public contract." \
  --acceptance "cargo fmt --check, cargo test, cargo clippy --all-targets -- -D warnings if available, and RUSTDOCFLAGS='-D warnings' cargo doc --no-deps have results recorded via bd update <id> --append-notes; only mechanical formatting/doc fixes are made directly in this bead; behavioral failures become follow-up beads." \
  --silent)
bd dep add "$FINAL_GATES" "$INTEGRATION_TESTS"
bd dep add "$FINAL_GATES" "$HANDOFF_DOC"

echo ""
echo "Bead graph created for epic: $EPIC"
echo "View with:"
echo "  bd show $EPIC"
echo "  bd children $EPIC"
echo "  bd ready"
