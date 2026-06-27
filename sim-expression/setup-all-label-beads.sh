#!/bin/bash
# Project: sim-expression
# Change: Add `all` flow-rate label form and widen flow-rate return contract
# Generated: 2026-06-27
#
# Ralph-oriented graph:
# - The setup-only analysis/design work is captured and closed up front.
# - Every open implementation bead is expected to leave the branch green.
# - No bead intentionally commits failing tests or a half-implemented AST state.

set -e

if [ ! -d ".beads" ]; then
    bd init
fi

echo "Creating sim-expression all-label change beads..."

# ========================================
# Parent epic - organizational rollup only.
# Do not add blocking deps to or from it; ordering edges below are between
# child task beads only.
# ========================================

EPIC=$(bd create "Epic: Add all flow-rate label form to sim-expression" \
  -t epic \
  -p 0 \
  -l epic,all-label,flow-rate \
  --description "Add the lowercase \`all\` resource-connection flow-rate label form to sim-expression. The form classifies a label as saturating to all resources available at the engine call site; sim-expression must not inspect pool availability. This intentionally widens the public \`evaluate_flow_rate\` return contract from \`i64\` to a richer type consumed by sim-engine in the next cross-repo step." \
  --silent)
bd update "$EPIC" --status in_progress

# ========================================
# Setup decisions already completed by this script.
# These are closed so /ralph starts with executable, reviewable work.
# ========================================

ANALYZE_PIPELINE=$(bd create "Analyze current fixed-rate pipeline and downstream flow.rs seam" \
  -p 0 \
  -l analysis \
  --parent "$EPIC" \
  --description "Setup artifact only. Analysis is captured in this bead's notes so /ralph does not need a read-only branch." \
  --notes "Current pipeline: src/token.rs tokenizes integer literals; src/ast.rs has Expr::FixedRate(i64); src/eval.rs parses empty input as default 1 and returns Result<i64, LabelError>; tests/flow_rate.rs covers public fixed-rate behavior; downstream ../sim-engine/src/flow.rs calls evaluate_flow_rate directly from resolve_flow_rate and currently returns Result<i64, EngineError>. No in-repo docs/specs or docs/adr exist; authoritative docs are ~/docs/simulation/05-labels-and-expressions.md and ~/docs/simulation/03-nodes.md." \
  --silent)
bd close "$ANALYZE_PIPELINE" --reason "Analysis captured during setup; no Ralph branch needed."

DECIDE_CONTRACT=$(bd create "Decide and document the FlowRate return contract and casing policy" \
  -p 0 \
  -l design \
  --parent "$EPIC" \
  --description "Setup artifact only. The design decision is captured in this bead's design field so /ralph starts with implementation work." \
  --design "Decision: expose a public FlowRate enum and change evaluate_flow_rate(label, env, rng) to return Result<FlowRate, LabelError> while keeping the env/rng parameters unchanged. FlowRate has Fixed(i64) and All variants. Fixed labels keep existing semantics: absent/empty/whitespace => Fixed(1), digit runs => Fixed(n), signed/dice/multi-token/malformed => Parse, overflow => OutOfRange. The all form is lowercase-only; surrounding whitespace is accepted, but All/ALL/mixed-token/adjacent identifier forms are Parse errors. sim-expression only classifies All; sim-engine resolves it against origin pool availability in the next cross-repo step. Reject sentinel approaches such as i64::MAX." \
  --silent)
bd close "$DECIDE_CONTRACT" --reason "Contract and casing policy captured during setup."

# ========================================
# Phase 1: Public contract, preserving existing behavior.
# ========================================

INTRODUCE_FLOW_RATE=$(bd create "Introduce FlowRate return type and update fixed-rate API tests" \
  -p 0 \
  -l impl,api,testing \
  --parent "$EPIC" \
  --description "Green Ralph slice. Implement the public FlowRate return contract for existing fixed-rate behavior only. In src/eval.rs, define public FlowRate with Fixed(i64) and All variants; change evaluate_flow_rate(label, env, rng) to return Result<FlowRate, LabelError> while keeping env/rng parameters unchanged; map all existing fixed-rate outcomes to FlowRate::Fixed(n). Re-export FlowRate from src/lib.rs. Update tests/flow_rate.rs and src/eval.rs tests so current fixed-rate behavior passes with FlowRate::Fixed: absent/empty/whitespace => Fixed(1); digit runs => Fixed(n); signed/dice/multi-token/malformed => Parse; overflow => OutOfRange; no RNG draws. Do not implement lowercase all parsing in this bead. Acceptance: cargo fmt --check, cargo test, cargo clippy --all-targets -- -D warnings all pass. Reservation: src/eval.rs, src/lib.rs, tests/flow_rate.rs." \
  --silent)
bd dep add "$INTRODUCE_FLOW_RATE" "$DECIDE_CONTRACT"

# ========================================
# Phase 2: `all` grammar implementation, end to end.
# ========================================

IMPLEMENT_ALL=$(bd create "Implement lowercase all flow-rate form end to end" \
  -p 0 \
  -l impl,grammar,testing \
  --parent "$EPIC" \
  --description "Green Ralph slice. Implement the lowercase all flow-rate form end to end in one iteration so main stays green. In src/token.rs, recognize exactly lowercase all as a narrow keyword while preserving integer tokenization and whitespace skipping; reject All, ALL, allx, xall, and unrelated identifiers as LabelError::Parse. In src/ast.rs, add Expr::All alongside Expr::FixedRate(i64). In src/eval.rs, parse exactly one all token to Expr::All and evaluate it to FlowRate::All without reading Environment, Rng, or origin pool availability. Reject mixed-token forms such as all 1, 1 all, and all all as Parse. Add/update tokenizer, parser/evaluator, and public integration tests for all, surrounding whitespace, casing variants, mixed forms, fixed-rate regressions, and no RNG draws. Acceptance: cargo fmt --check, cargo test, cargo clippy --all-targets -- -D warnings all pass. Reservation: src/token.rs, src/ast.rs, src/eval.rs, tests/flow_rate.rs." \
  --silent)
bd dep add "$IMPLEMENT_ALL" "$INTRODUCE_FLOW_RATE"

# ========================================
# Phase 3: Documentation.
# ========================================

UPDATE_DOCS=$(bd create "Update public docs and error docs for FlowRate and all" \
  -p 1 \
  -l docs \
  --parent "$EPIC" \
  --description "Green Ralph docs slice. Update crate docs in src/lib.rs, module docs/examples in src/eval.rs, README.md, CONTRIBUTING.md, and src/error.rs comments to describe evaluate_flow_rate -> Result<FlowRate, LabelError>, FlowRate::Fixed(i64), and FlowRate::All. Replace M1-only statements saying the public API shape cannot change or only returns i64. Document lowercase-only all, surrounding whitespace acceptance, casing/mixed-token rejection as Parse, no env/rng use, and the cross-repo rollout order: land sim-expression first, then update sim-engine/src/flow.rs to consume FlowRate. Remove all from the deferred/unsupported form list. Acceptance: cargo fmt --check, cargo test, and RUSTDOCFLAGS=\"-D warnings\" cargo doc --no-deps pass. Reservation: src/lib.rs, src/eval.rs, src/error.rs, README.md, CONTRIBUTING.md." \
  --silent)
bd dep add "$UPDATE_DOCS" "$IMPLEMENT_ALL"

# ========================================
# Phase 4: Final validation and handoff.
# ========================================

RUN_GATES=$(bd create "Run final all-label gates and record results" \
  -p 0 \
  -l testing,validation \
  --parent "$EPIC" \
  --description "Final validation slice, not an unbounded cleanup task. Run cargo fmt --check, cargo test, cargo clippy --all-targets -- -D warnings, and RUSTDOCFLAGS=\"-D warnings\" cargo doc --no-deps after the all-label implementation and docs are complete. Record the command results in this bead's notes. If failures require source edits beyond trivial same-slice fixes, create follow-up beads instead of broadening this task. Verify fixed-integer behavior is unchanged, lowercase all returns FlowRate::All, invalid casing/mixed forms error cleanly, and no tests depend on origin pool availability. Reservation: validation only; source edits only for trivial gate fallout discovered by these commands." \
  --silent)
bd dep add "$RUN_GATES" "$UPDATE_DOCS"

SIM_ENGINE_HANDOFF=$(bd create "Create sim-engine handoff artifact for consuming FlowRate::All" \
  -p 1 \
  -l docs,handoff,cross-repo \
  --parent "$EPIC" \
  --description "Create a durable checked-in handoff artifact, docs/handoff/all-flow-rate.md, for step 3 of the cross-repo rollout. Include the exact new sim-expression public contract, the lowercase-only all policy, examples of FlowRate::Fixed and FlowRate::All, and the requirement that ../sim-engine/src/flow.rs update resolve_flow_rate from returning the expression result directly to matching FlowRate::Fixed(n) vs FlowRate::All and resolving All against connected pool supply. Do not edit sim-engine from this repository. Acceptance: the handoff doc is committed, references the final validated API, and cargo test still passes if docs/examples affect Rust doctests. Reservation: docs/handoff/all-flow-rate.md." \
  --silent)
bd dep add "$SIM_ENGINE_HANDOFF" "$RUN_GATES"

echo ""
echo "Bead graph created for epic: $EPIC"
echo "View with:"
echo "  bd show $EPIC"
echo "  bd children $EPIC"
echo "  bd ready"
echo "  bd dep cycles"
