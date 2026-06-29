#!/bin/bash
# Project: sim-engine
# Change: Implement label and node modifiers
# Generated: 2026-06-29

set -euo pipefail

if [ ! -d ".beads" ]; then
    bd init
fi

echo "Creating sim-engine modifier change beads..."

if { bd list --status=open; bd list --status=in_progress; } | grep -Fq "Epic: Implement label and node modifiers in sim-engine"; then
  echo "Modifier bead graph already exists; not creating a duplicate epic."
  exit 0
fi

EPIC=$(bd create "Epic: Implement label and node modifiers in sim-engine" \
  -t epic \
  -p 0 \
  -l epic,modifiers,sim-engine \
  --description "Implement the sim-spec modifier extension in sim-engine: re-vendor the schema, consume sim_expression::evaluate_modifier, validate label-modifier and node-modifier endpoint shapes, track per-origin-pool deltaS, update label-modifier resource rates with one-step latency, apply node-modifier pool deltas before record/end-condition checks, and prove exact conformance against the new sim-spec modifier fixtures." \
  --acceptance "The new modifier fixtures engine-of-growth, node-modifier-fractional, and node-modifier-integer match sim-spec exactly; cargo test passes; the schema diff against ../sim-spec/schema/diagram.schema.json is clean; sim-spec conformance passes for the modifier fixtures; modifiers do not change PRNG draw order." \
  --silent)
bd update "$EPIC" --status in_progress

# ========================================
# Phase 1: Analysis and preparation
# ========================================

ANALYZE=$(bd create "Analyze current modifier-adjacent seams before implementation" \
  -p 0 \
  -l analysis \
  --parent "$EPIC" \
  --description "Review the current code and upstream contracts before editing behavior. Inspect src/engine.rs run loop, activators_by_target, flow_order, end-condition ordering, run_multiple, src/validate.rs endpoint checks, src/model.rs load_value validation layering, src/nodes.rs PoolState staging and commit, src/flow.rs and src/condition.rs wrapper patterns, src/error.rs variants, tests/load.rs, tests/run.rs, tests/adapter.rs, schema/diagram.schema.json, and the monorepo-root workflow ../.github/workflows/sim-engine-ci.yml. Do not create a nested sim-engine/.github workflow. Cross-check sim-spec docs/contract-m1.md, docs/DEVIATIONS.md, the three modifier fixtures, and sim-expression's public evaluate_modifier API." \
  --acceptance "A bd note records the exact files inspected, current schema drift status, absent/present CI drift guard status, the intended module for resolve_modifier/apply_modifier_delta, and the risk areas for PRNG order, state endpoint classification, and end-condition ordering." \
  --silent)

SCHEMA=$(bd create "Re-vendor modifier-capable diagram schema and add schema drift guard" \
  -p 0 \
  -l prep,schema,ci \
  --parent "$EPIC" \
  --description "Replace schema/diagram.schema.json with a byte-exact copy of ../sim-spec/schema/diagram.schema.json, including modifierLabel, stateConnection.label anyOf, and refreshed descriptions. Update schema/README.md if needed so the vendor path and diff command remain correct. Update the monorepo-root workflow ../.github/workflows/sim-engine-ci.yml, not a nested sim-engine/.github workflow, so CI runs cargo build/test from working-directory sim-engine and a diff -u between sim-spec/schema/diagram.schema.json and sim-engine/schema/diagram.schema.json in the monorepo checkout layout." \
  --acceptance "cmp -s schema/diagram.schema.json ../sim-spec/schema/diagram.schema.json succeeds; the workflow contains a schema-drift step that fails on mismatch; cargo test still reaches the validation layer rather than failing schema compilation." \
  --silent)
bd dep add "$SCHEMA" "$ANALYZE"

MODIFIER_WRAPPER=$(bd create "Add modifier error variant and sim-expression wrapper" \
  -p 0 \
  -l impl,api \
  --parent "$EPIC" \
  --description "Add EngineError::Modifier(sim_expression::LabelError) in src/error.rs with Display and Error::source behavior parallel to Flow and Condition. Add a small resolve_modifier(label: &str) -> Result<sim_expression::Modifier, EngineError> wrapper in either a new src/modifier.rs module or src/flow.rs, mirroring resolve_flow_rate and resolve_condition without re-parsing labels. Update src/lib.rs/module wiring as needed. Do not overload Flow or Condition for modifier parse failures." \
  --acceptance "Malformed modifier labels surface as EngineError::Modifier in focused unit tests; existing Flow and Condition tests still pass unchanged; no local modifier parser is introduced." \
  --silent)
bd dep add "$MODIFIER_WRAPPER" "$ANALYZE"

# ========================================
# Phase 2: Validation
# ========================================

VALIDATION_CLASSIFIER=$(bd create "Implement state-label classification helpers for conditions, label modifiers, and node modifiers" \
  -p 0 \
  -l impl,validation \
  --parent "$EPIC" \
  --description "In src/validate.rs, introduce helper logic that classifies each state connection by resolved origin/target and label category. A condition label is one that resolves through resolve_condition for activator endpoints. A modifier label is one that resolves through resolve_modifier. Modifier targets resolve to a pool node for node modifiers, or to a resource connection id for label modifiers only when no node has that id. Keep the logic deterministic and collect one validation message per violation." \
  --acceptance "Helper tests or targeted validation tests prove condition labels and modifier labels are distinguished without consuming PRNG; an ambiguous target id is not silently resolved to a connection when a node with that id exists." \
  --silent)
bd dep add "$VALIDATION_CLASSIFIER" "$SCHEMA"
bd dep add "$VALIDATION_CLASSIFIER" "$MODIFIER_WRAPPER"

VALIDATION_RULES=$(bd create "Extend check_endpoints for modifier endpoints, fixed-rate label targets, id disjointness, and no chaining" \
  -p 0 \
  -l impl,validation \
  --parent "$EPIC" \
  --description "Extend src/validate.rs check_endpoints. Accept modifier label plus pool-origin-to-resource-connection-id as a label modifier only when the target connection is kind resource, the modifier label is integer-only (denominator == 1 / no slash; fractional label modifiers are invalid), and the target resource connection's own label is syntactically the canonical fixed non-negative integer pattern ^(0|[1-9][0-9]*)$ without invoking evaluate_flow_rate or consuming PRNG. Accept fractional or integer modifier labels for pool-origin-to-pool-target node modifiers. Reject modifier labels targeting source, drain, endCondition, or converter nodes; condition labels on pool-to-pool or pool-to-connection state endpoints; non-pool modifier origins; modifier chaining where a modifier origin pool is itself a node-modifier target; and any diagram containing a modifier where node ids and connection ids are not disjoint. Ensure state connections remain excluded from outbound pull and capacity inbound resource-counting rules." \
  --acceptance "Validation reports deterministic EngineError::Validation messages for each rejected pairing and accepts the three sim-spec modifier fixtures after schema re-vendor; existing activator/endCondition validations continue passing." \
  --silent)
bd dep add "$VALIDATION_RULES" "$VALIDATION_CLASSIFIER"

VALIDATION_TESTS=$(bd create "Add accepted and rejected validation coverage for modifier diagrams" \
  -p 0 \
  -l testing,validation \
  --parent "$EPIC" \
  --description "Extend tests/load.rs and src/validate.rs tests in the existing style. Add accepted cases for node modifiers and integer label modifiers. Add rejected cases for fractional label modifiers targeting resource connections, modifier label targeting source, drain, endCondition, converter, missing resource connection, non-resource connection if representable, label modifier targeting all, label modifier targeting dice, label modifier targeting any non-canonical fixed label the schema permits, non-pool modifier origin, condition label on pool-to-pool, condition label on pool-to-resource-connection-id, cross-kind id collision in any modifier diagram, ambiguous target id resolving to a node rather than a connection, and modifier chaining. Keep each assertion focused on EngineError::Validation with one message per violation and prove target-label checks do not consume PRNG." \
  --acceptance "cargo test for load/validate coverage passes; each prompt-listed validation rejection has a targeted test; accepted modifier fixtures load successfully." \
  --silent)
bd dep add "$VALIDATION_TESTS" "$VALIDATION_RULES"

# ========================================
# Phase 3: Runtime primitives
# ========================================

POOL_DELTA=$(bd create "Add signed modifier-delta application to PoolState" \
  -p 1 \
  -l impl,nodes \
  --parent "$EPIC" \
  --description "In src/nodes.rs, add PoolState::apply_modifier_delta(delta: i64) or equivalent. It applies a signed post-commit node-modifier delta directly to the held u64 count after resource commit, saturating/clamping at zero for negative results. Positive node-modifier deltas bypass resource-inbound capacity/overflow rules, matching sim-spec's reference adapter; do not route them through staged inbound or free-space logic. Keep staged inbound/outbound semantics unchanged and call this only after resource commit." \
  --acceptance "Unit tests cover positive delta, negative delta clamping to zero, zero delta no-op, positive delta on a capacity-limited pool bypassing the capacity cap, and no interference with staged commit clearing; existing PoolState tests pass." \
  --silent)
bd dep add "$POOL_DELTA" "$ANALYZE"

APPLY_HELPER=$(bd create "Implement pinned modifier apply helper including fractional anchors" \
  -p 0 \
  -l impl,modifiers \
  --parent "$EPIC" \
  --description "Add the concrete apply_modifier(modifier, deltaS) -> Result<i64, EngineError> helper near the resolve_modifier wrapper. Integer modifiers use checked numerator * deltaS when denominator == 1. Fractional modifiers must transcribe sim-spec docs/DEVIATIONS.md D3 exactly: deltaS == 0 returns 0; raw numerator -2 denominator 4 with deltaS == 1 returns -2; raw numerator 1 denominator 3 with deltaS == 1 returns 0; all other fractional cases use checked multiplication followed by truncation toward zero of numerator * deltaS / denominator. Match raw unreduced numerator/denominator values from sim-expression. On multiplication overflow, return an EngineError with clear modifier-application context rather than saturating or wrapping; add a new engine error variant only if existing variants do not fit cleanly." \
  --acceptance "Unit tests cover +2 with deltaS 3, -1 with deltaS 4, deltaS 0 for fractional and integer forms, the raw -2/4 and +1/3 anchors at deltaS 1, a non-anchor fractional fallback, negative deltaS fallback behavior, and checked-multiply overflow surfacing as an error." \
  --silent)
bd dep add "$APPLY_HELPER" "$MODIFIER_WRAPPER"

# ========================================
# Phase 4: Engine implementation
# ========================================

ENGINE_BINDINGS=$(bd create "Build deterministic modifier bindings and initialize evolving label rates" \
  -p 0 \
  -l impl,engine \
  --parent "$EPIC" \
  --description "In src/engine.rs, build modifier bindings once before the step loop, similar to activators_by_target. Each binding records the state connection id, origin pool id, target kind, target id, and parsed Modifier. Sort application by state connection id for deterministic order. For every label-modifier-targeted resource connection, initialize an evolving signed i64 rate from the target resource connection's canonical fixed non-negative integer label using syntactic parsing, not evaluate_flow_rate, so dice/default/all labels cannot draw PRNG or slip through. Keep non-targeted resource connections on the existing resolve_flow_rate path." \
  --acceptance "Focused tests or implementation assertions prove modifier bindings ignore activator state connections, parse state labels via resolve_modifier, sort by connection id, initialize label rates only from canonical fixed non-negative resource labels, and reject/avoid fractional label modifiers because validation already enforces denominator == 1 for label targets." \
  --silent)
bd dep add "$ENGINE_BINDINGS" "$VALIDATION_RULES"
bd dep add "$ENGINE_BINDINGS" "$APPLY_HELPER"

ENGINE_RATE_USE=$(bd create "Use evolving label-modifier rates in the resource connection loop without changing PRNG order" \
  -p 0 \
  -l impl,engine \
  --parent "$EPIC" \
  --description "Update the resource connection loop in src/engine.rs so a resource connection targeted by one or more label modifiers uses max(0, evolving_rate) as its FlowRate::Fixed value instead of calling resolve_flow_rate. Keep the signed evolving rate so negative values can later recover. Connections without label modifiers must call resolve_flow_rate exactly as before. Inhibited source/drain connections still skip before any label evaluation or dice draw. Do not add PRNG draws for modifiers." \
  --acceptance "Existing dice draw-order known-answer tests still pass; targeted fixed-rate connections use max(0, evolving_rate) without calling resolve_flow_rate; non-targeted dice and all labels behave unchanged." \
  --silent)
bd dep add "$ENGINE_RATE_USE" "$ENGINE_BINDINGS"

ENGINE_DELTAS=$(bd create "Apply post-commit node modifiers and next-step label-rate updates from per-origin deltaS" \
  -p 0 \
  -l impl,engine \
  --parent "$EPIC" \
  --description "After the existing pool commit loop in src/engine.rs, compute deltaS for each pool as committed_value minus start-of-step snapshot_value. Before the record loop, apply every node modifier's summed apply_modifier(M, deltaS(origin)) to its target pool through PoolState::apply_modifier_delta. Then update every label-modifier target's evolving signed rate by the sum of apply_modifier(M, deltaS(origin)) for use on the next step. Ensure endCondition checks remain after modifier application and therefore observe the same value as the recorded series. No chaining is assumed because validation rejects it." \
  --acceptance "Engine-level tests prove first node-modifier effects appear in series[1], label-rate updates take effect one step later, a driven-negative label rate moves zero while retaining signed state for later recovery, deltaS == 0 causes no modifier effect, end-condition ordering is documented, and run_multiple remains deterministic with modifiers." \
  --silent)
bd dep add "$ENGINE_DELTAS" "$ENGINE_RATE_USE"
bd dep add "$ENGINE_DELTAS" "$POOL_DELTA"

RUN_MULTIPLE_DOC=$(bd create "Document and verify run_multiple modifier behavior" \
  -p 2 \
  -l docs,engine,testing \
  --parent "$EPIC" \
  --description "Update src/engine.rs run_multiple documentation and tests as needed. Modifiers are deterministic and consume no PRNG, so Multiple Run remains well-defined. Keep the existing endCondition rejection. Add a small fixed/modifier multiple-run regression if it fits existing test patterns, but keep this increment's conformance fixtures single-run." \
  --acceptance "run_multiple docs explicitly state modifier behavior; existing batch tests pass; any added batch regression confirms deterministic modifier output across iterations." \
  --silent)
bd dep add "$RUN_MULTIPLE_DOC" "$ENGINE_DELTAS"

# ========================================
# Phase 5: Fixture and adapter conformance
# ========================================

ENGINE_FIXTURE_TESTS=$(bd create "Add run-level tests for all modifier fixtures and core edge cases" \
  -p 0 \
  -l testing,engine \
  --parent "$EPIC" \
  --description "Extend tests/run.rs using the existing sim-spec fixture helpers. Include the exact engine-of-growth, node-modifier-fractional, and node-modifier-integer fixtures from ../sim-spec/fixtures. Add focused diagrams for label-rate floor-at-zero with later recovery if feasible, integer node-modifier accumulation, fractional anchors, deltaS == 0 no-op, and a node modifier targeting a capacity-limited pool to prove modifier deltas apply directly and bypass resource-inbound capacity rules while still clamping at zero. Keep expected arrays derived from the step loop, not closed-form shortcuts." \
  --acceptance "The three modifier fixture tests assert byte-exact series against expect; focused edge-case tests cover the prompt-listed runtime behaviors; cargo test passes." \
  --silent)
bd dep add "$ENGINE_FIXTURE_TESTS" "$ENGINE_DELTAS"

ADAPTER_CONFORMANCE=$(bd create "Extend adapter and CI conformance coverage for modifier fixtures" \
  -p 1 \
  -l testing,adapter,ci \
  --parent "$EPIC" \
  --description "Update the monorepo-root workflow ../.github/workflows/sim-engine-ci.yml so the sim-conform conformance step must include engine-of-growth, node-modifier-fractional, and node-modifier-integer fixtures through the built sim-engine-adapter. Optionally also extend tests/adapter.rs with subprocess round-trips for the three modifier fixtures. Keep stdout exactly the adapter result object, with no diagnostics on success. Do not create a nested sim-engine/.github workflow." \
  --acceptance "CI conformance through ../.github/workflows/sim-engine-ci.yml is mandatory for engine-of-growth, node-modifier-fractional, and node-modifier-integer; adapter subprocess tests may additionally cover them; existing adapter error discipline remains intact." \
  --silent)
bd dep add "$ADAPTER_CONFORMANCE" "$ENGINE_FIXTURE_TESTS"
bd dep add "$ADAPTER_CONFORMANCE" "$SCHEMA"

DOCS=$(bd create "Update engine docs and comments for modifier timing and validation constraints" \
  -p 2 \
  -l docs \
  --parent "$EPIC" \
  --description "Update concise local documentation only where it prevents future ambiguity: src/engine.rs module docs for the modifier phase, src/validate.rs module docs for new state endpoint pairs and id disjointness, src/model.rs load_value docs for schema/typed/referential layers, and CONTRIBUTING.md or schema/README.md if they mention the older no-modifier surface. Avoid broad prose rewrites." \
  --acceptance "Docs accurately state post-commit/pre-record node modifier timing, next-step label-rate latency, no PRNG consumption, id disjointness, no chaining, and fixed-integer-only label-modifier targets." \
  --silent)
bd dep add "$DOCS" "$ENGINE_DELTAS"
bd dep add "$DOCS" "$VALIDATION_TESTS"

# ========================================
# Phase 6: Final gates
# ========================================

FINAL_GATES=$(bd create "Run final modifier quality gates and record results" \
  -p 0 \
  -l testing,validation \
  --parent "$EPIC" \
  --description "Run the final gates for the whole modifier increment: cargo fmt --check, cargo test, cargo clippy --all-targets -- -D warnings if available, RUSTDOCFLAGS='-D warnings' cargo doc --no-deps if practical, cmp -s schema/diagram.schema.json ../sim-spec/schema/diagram.schema.json, and sim-spec conformance through the adapter for the full fixture set or at least every modifier fixture plus existing known-answer fixtures. Confirm ../.github/workflows/sim-engine-ci.yml includes the three modifier fixtures and that modifier arithmetic overflow uses checked multiplication rather than saturation. If a behavioral failure appears, create a follow-up bead and make this gate depend on it rather than hiding the issue in notes." \
  --acceptance "All final gate commands and their results are recorded with bd update --append-notes; the working tree is formatted; no modifier regression remains; any deliberately deferred issue has a concrete follow-up bead." \
  --silent)
bd dep add "$FINAL_GATES" "$ADAPTER_CONFORMANCE"
bd dep add "$FINAL_GATES" "$RUN_MULTIPLE_DOC"
bd dep add "$FINAL_GATES" "$DOCS"

echo ""
echo "Bead graph created for epic: $EPIC"
echo "View with:"
echo "  bd show $EPIC"
echo "  bd children $EPIC"
echo "  bd ready"
