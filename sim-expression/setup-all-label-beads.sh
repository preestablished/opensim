#!/bin/bash
# Project: sim-expression
# Change: Add `all` flow-rate label form and widen flow-rate return contract
# Generated: 2026-06-27

set -e

# Initialize beads if needed
if [ ! -d ".beads" ]; then
    bd init
fi

echo "Creating sim-expression all-label change beads..."

# ========================================
# Parent epic - every task below is parented to it (--parent "$EPIC").
# The epic is an organizational rollup only. Do not add blocking deps to or
# from it; ordering edges below are between task beads only.
# ========================================

EPIC=$(bd create "Epic: Add all flow-rate label form to sim-expression" \
  -t epic \
  -p 0 \
  -l epic,all-label,flow-rate \
  --description "Add the lowercase \`all\` resource-connection flow-rate label form to sim-expression. The form classifies a label as saturating to all resources available at the engine call site; sim-expression must not inspect pool availability. This intentionally widens the public \`evaluate_flow_rate\` return contract from \`i64\` to a richer type consumed by sim-engine in the next cross-repo step." \
  --silent)
bd update "$EPIC" --status in_progress

# ========================================
# Phase 1: Analysis & preparation
# ========================================

ANALYZE_PIPELINE=$(bd create "Analyze current fixed-rate pipeline and downstream flow.rs seam" \
  -p 0 \
  -l analysis \
  --parent "$EPIC" \
  --description "Inspect src/token.rs, src/ast.rs, src/eval.rs, src/error.rs, src/lib.rs, tests/flow_rate.rs, README.md, CONTRIBUTING.md, ~/docs/simulation/05-labels-and-expressions.md, ~/docs/simulation/03-nodes.md, and ../sim-engine/src/flow.rs. Record the current tokenizer -> AST -> evaluator split, the existing \`Expr::FixedRate(i64)\` node, the current \`evaluate_flow_rate -> Result<i64, LabelError>\` seam, and the downstream \`resolve_flow_rate\` dependency. Note that local docs/specs and docs/adr directories do not exist in this crate; the authoritative design docs are under ~/docs/simulation/. Reservation: read-only analysis, no code files." \
  --silent)

DECIDE_CONTRACT=$(bd create "Decide and document the FlowRate return contract and casing policy" \
  -p 0 \
  -l design \
  --parent "$EPIC" \
  --description "Make the public API decision before implementation. Recommended contract: add a public \`FlowRate\` enum with \`Fixed(i64)\` and \`All\` variants, then change \`evaluate_flow_rate(label, env, rng)\` to return \`Result<FlowRate, LabelError>\` without changing the env/rng parameters. Explicitly reject sentinels such as \`i64::MAX\`. Decide the keyword policy: accept lowercase \`all\` and surrounding whitespace such as \`\" all \"\`; reject \`All\`, \`ALL\`, and any mixed token forms such as \`all 1\`, \`1 all\`, or \`allx\` as \`LabelError::Parse\`. Capture that sim-engine resolves \`FlowRate::All\` against origin pool availability after this crate lands. Reservation: design notes only; implementation follows in later beads." \
  --silent)
bd dep add "$DECIDE_CONTRACT" "$ANALYZE_PIPELINE"

ADD_CONTRACT_TESTS=$(bd create "Add API contract tests for FlowRate fixed values and all keyword behavior" \
  -p 0 \
  -l prep,testing \
  --parent "$EPIC" \
  --description "Update tests/flow_rate.rs first to describe the intended public surface: import \`FlowRate\`; have helpers return \`Result<FlowRate, LabelError>\`; assert absent/empty/whitespace returns \`FlowRate::Fixed(1)\`; fixed integer labels return \`FlowRate::Fixed(n)\`; lowercase \`all\` and \`\" all \"\` return \`FlowRate::All\`; \`All\`, \`ALL\`, mixed-token labels, signed labels, dice forms, and malformed input return \`LabelError::Parse\`; integer overflow remains \`LabelError::OutOfRange\`; evaluating fixed labels and \`all\` never draws from Rng. These tests may fail until implementation beads land. Reservation: tests/flow_rate.rs." \
  --silent)
bd dep add "$ADD_CONTRACT_TESTS" "$DECIDE_CONTRACT"

# ========================================
# Phase 2: Public contract implementation
# ========================================

INTRODUCE_FLOW_RATE=$(bd create "Introduce public FlowRate enum and widen evaluate_flow_rate return type" \
  -p 0 \
  -l impl,api \
  --parent "$EPIC" \
  --description "In src/eval.rs, define the public return type \`FlowRate { Fixed(i64), All }\` (or an equivalent agreed richer type from the design bead) with derives suitable for tests and downstream matching. Change \`evaluate_flow_rate\` to return \`Result<FlowRate, LabelError>\`, while keeping the \`label\`, \`env\`, and \`rng\` parameters unchanged. Initially map existing fixed-rate AST results to \`FlowRate::Fixed(n)\`. Re-export \`FlowRate\` from src/lib.rs. Update doctests in src/eval.rs enough to compile with the widened type. Do not implement \`all\` parsing in this bead. Reservation: src/eval.rs, src/lib.rs." \
  --silent)
bd dep add "$INTRODUCE_FLOW_RATE" "$ADD_CONTRACT_TESTS"

UPDATE_INTERNAL_FIXED_TESTS=$(bd create "Update existing fixed-rate unit tests for the widened FlowRate API" \
  -p 1 \
  -l testing \
  --parent "$EPIC" \
  --description "Update in-module tests in src/eval.rs and any fixed-rate assertions that still expect bare \`i64\`. Preserve all existing fixed-integer behavior: absent/empty/whitespace -> \`FlowRate::Fixed(1)\`; \`0\` through \`i64::MAX\` -> \`FlowRate::Fixed(n)\`; negative, dice, signs, multi-token labels, and trailing garbage remain parse errors; overflow remains out-of-range. Keep the seed-independence / no-Rng-draw tests. Reservation: src/eval.rs tests only." \
  --silent)
bd dep add "$UPDATE_INTERNAL_FIXED_TESTS" "$INTRODUCE_FLOW_RATE"

# ========================================
# Phase 3: `all` grammar implementation
# ========================================

TOKENIZE_ALL=$(bd create "Recognize lowercase all in the tokenizer without accepting other identifiers" \
  -p 0 \
  -l impl,grammar \
  --parent "$EPIC" \
  --description "In src/token.rs, add the minimal lexical support needed for the lowercase \`all\` keyword. Follow the existing grammar-light split: either add a dedicated \`Token::All\` or otherwise keep recognition explicit and narrow. Whitespace continues to be skipped. Reject \`All\`, \`ALL\`, \`allx\`, \`xall\`, and other identifiers as \`LabelError::Parse\`. Add tokenizer unit tests for lowercase \`all\`, surrounding whitespace, casing variants, adjacent junk, and coexistence with integer tokenization. Do not add tokens for dice, percentages, intervals, modifiers, ranges, triggers, descriptions, or functions. Reservation: src/token.rs." \
  --silent)
bd dep add "$TOKENIZE_ALL" "$INTRODUCE_FLOW_RATE"
bd dep add "$TOKENIZE_ALL" "$UPDATE_INTERNAL_FIXED_TESTS"

ADD_AST_ALL=$(bd create "Add Expr::All and parser handling for exactly one all token" \
  -p 0 \
  -l impl,grammar \
  --parent "$EPIC" \
  --description "In src/ast.rs, add \`Expr::All\` alongside the existing real fixed-rate variant \`Expr::FixedRate(i64)\`. In src/eval.rs parser logic, accept exactly one all token as \`Expr::All\`; keep an empty token slice as default fixed rate 1; keep exactly one integer as \`Expr::FixedRate(n)\`; reject multiple tokens and mixed forms like \`all 1\`, \`1 all\`, and \`all all\` as \`LabelError::Parse\`. Add focused unit tests for AST derives and parser/evaluator behavior. Reservation: src/ast.rs, src/eval.rs." \
  --silent)
bd dep add "$ADD_AST_ALL" "$TOKENIZE_ALL"

EVALUATE_ALL=$(bd create "Evaluate Expr::All to FlowRate::All without reading env or rng" \
  -p 0 \
  -l impl \
  --parent "$EPIC" \
  --description "Complete src/eval.rs so \`Expr::All\` evaluates to \`FlowRate::All\`. Confirm this classification does not inspect origin pool availability, Environment, or Rng; concrete saturation belongs in sim-engine after this crate lands. Keep fixed integer evaluation unchanged except for wrapping in \`FlowRate::Fixed\`. Update examples and comments that still say the result is a bare \`i64\`. Reservation: src/eval.rs." \
  --silent)
bd dep add "$EVALUATE_ALL" "$ADD_AST_ALL"

# ========================================
# Phase 4: Documentation and public surface cleanup
# ========================================

UPDATE_CRATE_DOCS=$(bd create "Update public docs for FlowRate and the all return contract" \
  -p 1 \
  -l docs \
  --parent "$EPIC" \
  --description "Update crate docs in src/lib.rs, module docs in src/eval.rs, README.md, and CONTRIBUTING.md to describe the widened public surface: \`evaluate_flow_rate -> Result<FlowRate, LabelError>\`, \`FlowRate::Fixed(i64)\`, and \`FlowRate::All\`. Replace M1-only statements saying the public API shape cannot change or only returns i64. Document lowercase-only \`all\`, surrounding whitespace acceptance, casing rejection, no env/rng use, and the cross-repo rollout order: land sim-expression first, then update sim-engine/src/flow.rs to consume the new contract. Reservation: src/lib.rs, src/eval.rs docs, README.md, CONTRIBUTING.md." \
  --silent)
bd dep add "$UPDATE_CRATE_DOCS" "$EVALUATE_ALL"

UPDATE_ERROR_DOCS=$(bd create "Clarify LabelError docs now that all is supported" \
  -p 2 \
  -l docs \
  --parent "$EPIC" \
  --description "Update src/error.rs comments and relevant README text so \`all\` is no longer described as a deferred or unsupported flow-rate form. Document that unsupported/malformed casing and mixed-token uses of \`all\` remain \`LabelError::Parse\`; \`UnsupportedForm\` is still not produced for lowercase \`all\`. Keep the error variant names and Display behavior unchanged unless a test demonstrates a necessary wording-only update. Reservation: src/error.rs, README.md." \
  --silent)
bd dep add "$UPDATE_ERROR_DOCS" "$EVALUATE_ALL"

# ========================================
# Phase 5: Validation
# ========================================

RUN_REGRESSION=$(bd create "Run full sim-expression regression gates after all-label implementation" \
  -p 0 \
  -l testing,validation \
  --parent "$EPIC" \
  --description "Run and fix issues from the crate gates: \`cargo fmt --check\`, \`cargo test\`, \`cargo clippy --all-targets -- -D warnings\`, and \`RUSTDOCFLAGS=\"-D warnings\" cargo doc --no-deps\`. Verify fixed-integer behavior is unchanged, lowercase \`all\` returns \`FlowRate::All\`, invalid casing/mixed forms error cleanly, and no tests depend on origin pool availability. Reservation: whole crate during validation." \
  --silent)
bd dep add "$RUN_REGRESSION" "$UPDATE_CRATE_DOCS"
bd dep add "$RUN_REGRESSION" "$UPDATE_ERROR_DOCS"

VERIFY_DEP_GRAPH=$(bd create "Verify Beads graph health for the all-label epic" \
  -p 2 \
  -l validation \
  --parent "$EPIC" \
  --description "After this script has run, verify \`bd children $EPIC\` lists every task bead, \`bd ready\` shows only dispatchable analysis/prep work and not the epic, and \`bd dep cycles\` reports no cycles. This bead tracks task-graph hygiene only; it should not touch source files. Reservation: beads metadata only." \
  --silent)
bd dep add "$VERIFY_DEP_GRAPH" "$RUN_REGRESSION"

# ========================================
# Phase 6: Cross-repo handoff
# ========================================

SIM_ENGINE_HANDOFF=$(bd create "Prepare sim-engine handoff for consuming FlowRate::All" \
  -p 1 \
  -l docs,handoff,cross-repo \
  --parent "$EPIC" \
  --description "Write the handoff notes needed for step 3 of the cross-repo rollout. Include the exact new sim-expression public contract, the lowercase-only \`all\` policy, and the requirement that ../sim-engine/src/flow.rs update \`resolve_flow_rate\` from returning the expression result directly to matching \`FlowRate::Fixed(n)\` vs \`FlowRate::All\` and resolving \`All\` against connected pool supply. Do not edit sim-engine from this repository. Reservation: handoff text / bead notes only." \
  --silent)
bd dep add "$SIM_ENGINE_HANDOFF" "$RUN_REGRESSION"

echo ""
echo "Bead graph created for epic: $EPIC"
echo "View with:"
echo "  bd show $EPIC"
echo "  bd children $EPIC"
echo "  bd ready"
echo "  bd dep cycles"
