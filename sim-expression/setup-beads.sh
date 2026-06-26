#!/bin/bash
# Project: sim-expression — Milestone 1 (label & expression engine foundation)
# Generated: 2026-06-26
#
# M1 scope (deliberately minimal — see docs/prompts/bootstrap-milestone-1...md):
#   1. tokenizer -> AST -> evaluator pipeline, built to be extended additively
#   2. public evaluation API: evaluate_flow_rate + Environment/Rng traits + LabelError
#   3. exactly ONE label form: fixed non-negative integer flow rate; absent/empty => 1
#   plus tests, CI, and docs. Nothing else (no dice/intervals/%/conditions/modifiers/
#   triggers/function-library/register-formulas, no WASM build, no sim-engine dep).
#
# Dependency shape:
#   scaffold -> {error-model, traits, ast} -> tokenizer -> evaluator+API
#            -> {tests, ci, docs-api, docs-contributing}

set -e

# Initialize beads if needed
if [ ! -d ".beads" ]; then
    bd init
fi

echo "Creating sim-expression M1 beads..."

# ========================================
# Phase 1: Scaffold
# ========================================

SCAFFOLD=$(bd create "Scaffold Cargo library crate for sim-expression" \
  -d "Create a plain Rust library crate (NOT a binary) that shares a runtime/ABI with sim-engine (which will link it directly in M3) — keep it dependency-light with no exotic crates. Files: Cargo.toml (name=sim-expression, edition 2021, [lib] crate, no non-std deps for M1), src/lib.rs (crate-level docs + module declarations: error, env, rng, token, ast, eval; re-export the public API surface), .gitignore (target/). Structure the crate so a later WASM build is additive, but DO NOT add any wasm config/targets now. Do NOT depend on sim-engine. Reservation: Cargo.toml, src/lib.rs, .gitignore." \
  -p 0 -l prep --silent)

# ========================================
# Phase 2: Public-surface primitives (parallel after scaffold)
# ========================================

ERROR_MODEL=$(bd create "Define typed LabelError error model" \
  -d "src/error.rs: define a typed LabelError enum with variants for the M1 surface: parse error (malformed/garbage input), unsupported form (a syntactically-recognizable but deferred grammar form, e.g. D6/20%/intervals), and out-of-range (e.g. negative integer where a non-negative rate is required). Implement Display and std::error::Error. Evaluation must NEVER panic on malformed input — all bad input returns Err(LabelError). This type is part of the frozen public API (sim-engine M1 links against the name LabelError) — re-export from lib.rs. Reservation: src/error.rs." \
  -p 0 -l impl --silent)
bd dep add $ERROR_MODEL $SCAFFOLD

TRAITS=$(bd create "Define injected Environment and Rng traits" \
  -d "Define two injected (never global) traits that are part of the public API surface sim-engine depends on. src/env.rs: Environment trait exposing node-value lookup and the diagram default die (per 04-connections.md / 05-labels-and-expressions.md). src/rng.rs: a seedable Rng trait. M1's single form (integer literal) uses NEITHER at runtime, but both must exist now so randomness-bearing forms slot in later WITHOUT an API change. Add a doc comment on Rng noting the fixed seeded-PRNG draw-order rule from 02-simulation-engine.md that future forms must honor. Re-export Environment and Rng from lib.rs (frozen names). Reservation: src/env.rs, src/rng.rs." \
  -p 0 -l impl --silent)
bd dep add $TRAITS $SCAFFOLD

AST=$(bd create "Define AST for the M1 integer-literal form only" \
  -d "src/ast.rs: define the AST node type for M1. It must contain ONLY the fixed non-negative integer literal node (e.g. an enum with a single FixedRate(i64)/Literal variant). DO NOT pre-author node kinds, variants, or placeholders for any deferred form (dice, intervals, multipliers, percentages, conditions, ranges, modifiers, triggers, function calls). 'Extensible' means new variants can be ADDED later without changing the public API — not that placeholders ship now. Add a brief doc comment recording that growth is additive. Reservation: src/ast.rs." \
  -p 0 -l impl --silent)
bd dep add $AST $SCAFFOLD

# ========================================
# Phase 3: Tokenizer
# ========================================

TOKENIZER=$(bd create "Implement tokenizer for M1 label strings" \
  -d "src/token.rs: tokenize a label string into tokens. For M1 recognize ONLY: an integer-digit run and surrounding/whitespace handling. Return Err(LabelError::Parse) for characters that cannot begin a supported M1 token. Do NOT pre-author tokens for deferred forms (D, %, |, *, +/-, comparisons, parentheses, ':'); unsupported input surfaces as an error at parse/eval time rather than being half-tokenized. Keep tokenization a pure function (no I/O, no global state). Reservation: src/token.rs." \
  -p 0 -l impl --silent)
bd dep add $TOKENIZER $SCAFFOLD
bd dep add $TOKENIZER $ERROR_MODEL

# ========================================
# Phase 4: Evaluator + frozen public API
# ========================================

EVALUATOR=$(bd create "Implement evaluator and public evaluate_flow_rate API" \
  -d "src/eval.rs: implement the parse(tokens)->AST step and the evaluator. Freeze the public function signature EXACTLY: evaluate_flow_rate(label: &str, env: &impl Environment, rng: &mut impl Rng) -> Result<i64, LabelError>. Semantics: an absent/empty/whitespace-only label evaluates to the default 1 (per 04-connections.md); a fixed non-negative integer literal evaluates to that i64; a negative integer => Err(out-of-range); non-numeric/garbage/trailing-junk => Err(parse); a recognizable deferred form => Err(unsupported). Evaluation is pure and DETERMINISTIC — M1 uses no randomness so results are seed-independent (env/rng are accepted but unused at runtime). The value type is i64 (integer); design so a future broader value type is an additive change but DO NOT implement non-integer results now. Re-export evaluate_flow_rate from lib.rs. Reservation: src/eval.rs, plus the re-export line in src/lib.rs." \
  -p 0 -l impl --silent)
bd dep add $EVALUATOR $TOKENIZER
bd dep add $EVALUATOR $AST
bd dep add $EVALUATOR $ERROR_MODEL
bd dep add $EVALUATOR $TRAITS

# ========================================
# Phase 5: Tests, CI, docs (parallel after evaluator/API)
# ========================================

TESTS=$(bd create "Add unit/integration tests for fixed-rate form and validation" \
  -d "tests/flow_rate.rs (integration) and/or #[cfg(test)] modules: cover label-string -> expected-value over both valid and malformed input. Provide a minimal test Environment + Rng impl (the values are unused in M1 but needed to call the API). Valid: '0'=>0, '2'=>2, '13'=>13; absent (\"\"), empty, and whitespace-only => 1. Malformed/edge (each must Err cleanly with NO panic): negative ('-1'), non-numeric ('abc'), trailing garbage ('2x', '13 7'), and at least one deferred form ('D6','20%','1|4','2*D3','+2','>=4') asserting it errors rather than half-evaluating. Assert exact LabelError variants where it matters (negative => out-of-range; deferred form => unsupported). Reservation: tests/**." \
  -p 1 -l testing --silent)
bd dep add $TESTS $EVALUATOR

CI=$(bd create "Add CI workflow for build + test on every push" \
  -d ".github/workflows/ci.yml: run 'cargo build' and 'cargo test' on every push (and PR). Use a stable Rust toolchain. No network, no database, no service dependencies. Keep it minimal — build + test only (no wasm job, no extra lint gates required for M1, though cargo fmt --check / clippy may be added if cheap). Reservation: .github/workflows/ci.yml." \
  -p 1 -l impl --silent)
bd dep add $CI $EVALUATOR

DOCS_API=$(bd create "Document the frozen public evaluation API" \
  -d "Add rustdoc on the public items and a short README section documenting the contract sim-engine (M3) links against: evaluate_flow_rate(label, env, rng) -> Result<i64, LabelError>, the Environment and Rng traits, and LabelError. State explicitly that these names are frozen for M1 and that renaming any of them requires updating the sim-engine M1 prompt. Document the absent/empty => 1 default and that M1 evaluation is deterministic and seed-independent. Reservation: README.md and doc comments on already-defined public items." \
  -p 1 -l docs --silent)
bd dep add $DOCS_API $EVALUATOR

DOCS_GROWTH=$(bd create "Add CONTRIBUTING/architecture growth-discipline note" \
  -d "Add a short CONTRIBUTING.md (or docs/architecture.md) capturing the growth discipline: grammar grows ONE form at a time, in lockstep with what sim-engine needs, and the public API (evaluate_flow_rate/Environment/Rng/LabelError) stays stable across additions via additive AST node kinds + evaluator arms. Explicitly LIST the deferred grammar forms (dice Dx/yDx, probability x%, interval x|y, multiplier x*y, 'all', description prefix, state-connection modifiers/conditions/ranges/triggers, the math function library, and register formulas) as future milestones, and note the future shared label-conformance fixture idea (with sim-spec). Reservation: CONTRIBUTING.md / docs/architecture.md." \
  -p 2 -l docs --silent)
bd dep add $DOCS_GROWTH $EVALUATOR

echo ""
echo "Bead graph created! View with:"
echo "  bd ready              # List unblocked tasks"
echo "  bd dep tree           # Show dependency tree"
