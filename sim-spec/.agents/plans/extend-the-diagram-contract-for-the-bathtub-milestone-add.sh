#!/bin/bash
# Project: sim-spec
# Change: Extend diagram contract for Drain / bathtub milestone
# Generated: 2026-06-26

set -euo pipefail

if [ ! -d ".beads" ]; then
  bd init
fi

echo "Creating Drain / bathtub contract beads..."

EPIC=$(bd create "Epic: Extend diagram contract for Drain / bathtub milestone" -t epic -p 0 --labels epic,bathtub,drain --silent)
bd update "$EPIC" --status in_progress

ANALYZE_CONTRACT=$(bd create "Analyze current Drain contract expansion surface" -t task -p 1 --labels phase:analysis,area:docs,area:schema --no-inherit-labels --parent "$EPIC" --description "Inspect docs/contract-m1.md, docs/fixture-format.md, schema/diagram.schema.json, schema/tests/valid, and schema/tests/invalid. Confirm there are no docs/specs/ or docs/adr/ directories. Record current assumptions: source/pool-only node oneOf, version const 1, integer-only flowRateLabel, source->pool endpoint wording, strict additionalProperties, existing valid/invalid sample conventions, and unknown-node-type sentinel behavior." --acceptance "Notes identify the contract/schema assumptions that must change, the assumptions that must remain strict, and the sample naming/patterns to preserve." --silent)

ANALYZE_CONFORM=$(bd create "Analyze current sim-conform validation and adapter assumptions" -t task -p 1 --labels phase:analysis,area:rust,area:tests --no-inherit-labels --parent "$EPIC" --description "Inspect crates/sim-conform/src/fixture.rs, validate.rs, adapter_reference.rs, conform.rs, schema.rs, and crates/sim-conform/tests/cli.rs. Identify the typed serde model boundaries, referential validation rules, fixture self-consistency rules, reference adapter simulation shortcut, conformance diff invariants, and integration test patterns that the bathtub milestone must preserve or extend." --acceptance "Notes identify key APIs and integration points: Node enum, Node::show_in_chart, Node::initial_count, referential_violations, fixture_rule_violations, ReferenceAdapter::run/simulate, flow-rate parsing, schema embedding, and CLI sample loops." --silent)

VERSION_DECISION=$(bd create "Decide and document diagram version handling for Drain" -t decision -p 1 --labels phase:design,area:docs,compatibility --no-inherit-labels --parent "$EPIC" --description "Make the explicit version decision before implementation. Recommended decision: keep schema/diagram.schema.json version as const 1 because Drain, pool->drain, and all are additive for existing version-1 diagrams. If the decision differs, use enum [1, 2] rather than const 2 and create follow-up migration work for samples and fixtures." --acceptance "docs/contract-m1.md records the version decision and rationale before schema or fixture behavior changes land." --silent)

CONTRACT_DOCS=$(bd create "Update normative contract for Drain bathtub semantics" -t task -p 1 --labels phase:docs,area:docs,contract --no-inherit-labels --parent "$EPIC" --description "Update docs/contract-m1.md to include Drain nodes, source->pool and pool->drain resource connections, the all label form, start-of-step snapshot semantics, source pushes, drain pulls, min(rate, snapshot) saturation, all-as-full-snapshot-pull, defensive non-negative commits, drains holding no resources, no drain chart series, and at-most-one outbound pool->drain connection per pool. Keep no capacity, no colors beyond default, no randomness, and no future node types." --acceptance "The contract is internally consistent, keeps existing tap-and-bucket behavior valid, and names validate.rs as the owner of value-based endpoint checks." --silent)

FIXTURE_DOCS=$(bd create "Update fixture format docs for drain no-series behavior" -t task -p 2 --labels phase:docs,area:docs,fixtures --no-inherit-labels --parent "$EPIC" --description "Update docs/fixture-format.md only where needed for bathtub fixtures and drains. Preserve wrapper strictness, run.mode quick, N+1 series length, exact charted key set, non-negative integer series values, and baseline equality. Clarify that drains are not charted/held and therefore do not appear in expect.series." --acceptance "Fixture docs describe drain/no-series behavior without loosening existing fixture self-consistency rules." --silent)

SCHEMA_DRAIN=$(bd create "Extend JSON Schema with drain node and all label" -t task -p 1 --labels phase:implementation,area:schema --no-inherit-labels --parent "$EPIC" --description "Update schema/diagram.schema.json: add a drainNode \$def with type drain, required activationMode automatic, no resources property, showInChart const false, and additionalProperties false; include drainNode in node oneOf; widen flowRateLabel to accept literal all plus the current integer pattern; revise resourceConnection endpoint descriptions so they describe source->pool and pool->drain as validate.rs rules rather than a source-only origin and pool-only target; preserve version handling from the decision bead and strict additionalProperties everywhere. In the same Ralph iteration, repoint schema/tests/invalid/unknown-node-type.json from drain to a permanent synthetic type such as widget so the existing invalid-sample suite does not turn red after drain becomes schema-valid." --acceptance "Existing valid source->pool diagrams still validate, Drain-shaped diagrams are structurally valid, unsupported properties remain rejected, unknown-node-type remains invalid after drain becomes supported, and the schema itself compiles through the existing schema module tests." --silent)

FIXTURE_MODEL=$(bd create "Extend fixture serde model with Drain nodes" -t task -p 1 --labels phase:implementation,area:rust,fixture-model --no-inherit-labels --parent "$EPIC" --description "Update crates/sim-conform/src/fixture.rs to add a Node::Drain variant with id, optional label if schema permits it, activationMode, and showInChart handling matching the schema. Ensure drains are not charted, have no held resources, and keep existing Source and Pool behavior intact. Update Node::id, Node::show_in_chart, Node::initial_count, comments, and any unit expectations for the expanded node set." --acceptance "Schema-valid drain diagrams deserialize, unknown node types remain rejected by serde/schema, drains never appear charted through Node::show_in_chart, and Node::initial_count returns None for drains." --silent)

VALIDATE_MATRIX=$(bd create "Implement Drain endpoint matrix validation" -t task -p 1 --labels phase:implementation,area:rust,validation --no-inherit-labels --parent "$EPIC" --description "Update crates/sim-conform/src/validate.rs referential checks to accept source->pool and pool->drain only. Reject source->drain, drain->pool, pool->pool, drain origins/second-hop drain output, dangling ids, drains with resources if they reach typed validation, drain showInChart true if they reach typed validation, and more than one outbound pool->drain connection per pool. Keep fixture self-consistency checks strict and diagnostics clear enough for one-defect invalid samples." --acceptance "Unit tests cover the endpoint matrix and multi-outbound pool rejection, and existing fixture self-consistency rule tests continue to pass." --silent)

REFERENCE_ADAPTER=$(bd create "Implement bathtub snapshot pull semantics in reference adapter" -t task -p 1 --labels phase:implementation,area:rust,adapter --no-inherit-labels --parent "$EPIC" --description "Update crates/sim-conform/src/adapter_reference.rs to compute each step from a start-of-step snapshot. Source pushes add inbound by source->pool labels. Pool->drain connections pull min(rate, pool snapshot) or the full snapshot for label all. Commit pools as max(0, held_snapshot + inbound - outbound). Drains destroy pulled units, hold nothing, and emit no series. Parse all distinctly from integer labels and keep invalid labels as protocol errors for unvalidated input." --acceptance "Reference adapter unit tests prove bathtub growth [0,2,3,4,5,6], equilibrium [0,1,1,1,1,1], saturation/no-negative behavior, drain-all empties from snapshot, existing source->pool fixtures still pass, and a source feeding the same pool as an all drain does not affect the all pull until the next step." --silent)

VALID_SAMPLES=$(bd create "Add valid schema samples for Drain bathtub surface" -t task -p 2 --labels phase:samples,area:schema-tests --no-inherit-labels --parent "$EPIC" --description "Add schema/tests/valid samples for a minimal drain node, source->pool plus pool->drain topology, and the all flow-rate label. Follow existing sample style and keep each file focused on one positive capability where practical. These samples are validated through sim-conform validate, so this bead waits for the serde model and endpoint validation to understand the new shape." --acceptance "crates/sim-conform/tests/cli.rs validate_passes_every_valid_sample includes the new valid samples without special cases." --silent)

INVALID_SAMPLES=$(bd create "Add invalid samples for Drain validation matrix" -t task -p 2 --labels phase:samples,area:schema-tests,area:validation --no-inherit-labels --parent "$EPIC" --description "Add one-defect invalid samples under schema/tests/invalid for source->drain, drain->pool, pool->pool, drain as origin, drain with resources, drain showInChart true, multiple outbound pool->drain connections, and unsupported label forms beyond integer or all. The unknown-node-type sentinel itself is handled in the schema bead so main stays green immediately after the schema starts accepting drain." --acceptance "validate_rejects_every_invalid_sample rejects every new file, each invalid sample has one intended defect, and unknown-node-type remains invalid after drain becomes supported." --silent)

BATHTUB_FIXTURES=$(bd create "Add bathtub golden fixtures" -t task -p 2 --labels phase:fixtures,area:fixtures --no-inherit-labels --parent "$EPIC" --description "Add fixtures/bathtub-growth.json, fixtures/bathtub-equilibrium.json, a saturation fixture, and a drain-all fixture. Derive expect.series from the two-phase snapshot loop: growth uses source rate 2 and drain rate 1 from pool starting 0 for five steps, series [0,2,3,4,5,6]; equilibrium uses source rate 1 and drain rate 1, series [0,1,1,1,1,1]; saturation proves min(rate, snapshot) and no negative pool; drain-all uses an initially-filled pool with no same-step source feed so all empties it in one step." --acceptance "Every new fixture passes sim-conform validate, conforms against the reference adapter, includes no drain series, and keeps expect.series key sets exactly equal to charted pools." --silent)

CLI_TESTS=$(bd create "Expand CLI and conformance tests for bathtub fixtures" -t task -p 2 --labels phase:tests,area:tests --no-inherit-labels --parent "$EPIC" --description "Update crates/sim-conform/tests/cli.rs and relevant unit tests so validate covers every valid/invalid schema sample, validate covers all committed fixtures including bathtub fixtures, conform runs every committed fixture against the reference adapter, and a mutated bathtub expectation fails with a diagnostic proving the adapter computes independently rather than echoing expect." --acceptance "cargo test exercises schema sample loops, all fixtures, reference conformance for every fixture, and at least one mutated bathtub expected-series failure." --silent)

PUBLIC_DOCS=$(bd create "Update public docs and changelog for Drain milestone" -t task -p 3 --labels phase:docs,area:readme,area:changelog --no-inherit-labels --parent "$EPIC" --description "Review README.md, CHANGELOG.md, CONTRIBUTING.md, and docs/DEVIATIONS.md. Update only text that describes supported node types, connection topology, label forms, fixtures, growth discipline, or downstream contract expectations. Avoid unrelated editorial rewrites." --acceptance "Public docs no longer claim the supported surface is source->pool only where that would be false, and no unrelated documentation churn is introduced." --silent)

DOWNSTREAM_FOLLOWUP=$(bd create "Create sim-engine downstream schema vendoring follow-up" -t task -p 2 --labels phase:downstream,repo:sim-engine,cross-repo --no-inherit-labels --parent "$EPIC" --description "Create an explicit follow-up bead in the sim-engine tracker documenting that sim-engine must vendor the updated schema/diagram.schema.json byte-for-byte from sim-spec and implement the same Drain, pool->drain, all-label, and bathtub fixture semantics. Do not edit sim-engine from this repo; record the created sim-engine bead ID in this bead's notes. If the sim-engine tracker is unavailable, mark this bead blocked with the exact command/context needed for a human handoff." --acceptance "A tracked sim-engine follow-up exists with the required schema-copy and behavior work named explicitly, and this sim-spec bead records the downstream bead ID or a concrete blocker." --silent)

FINAL_VERIFY=$(bd create "Run final Drain bathtub verification gates" -t task -p 1 --labels phase:verification,area:ci --no-inherit-labels --parent "$EPIC" --description "Run final verification gates after implementation: cargo test from /Users/punk1290/git/opensim/sim-spec/crates/sim-conform; cargo run --manifest-path crates/sim-conform/Cargo.toml -- validate fixtures/*.json from /Users/punk1290/git/opensim/sim-spec; cargo run --manifest-path crates/sim-conform/Cargo.toml -- conform fixtures/*.json --engine reference from /Users/punk1290/git/opensim/sim-spec; confirm CLI tests cover all schema/tests/valid and schema/tests/invalid samples; inspect git diff --stat to confirm scope stayed inside intended docs/schema/fixtures/crates areas plus the downstream follow-up bead." --acceptance "All tests and conformance commands are green, diff scope is intentional, and any remaining work has a bead before the implementation session closes." --silent)

bd dep add "$VERSION_DECISION" "$ANALYZE_CONTRACT"
bd dep add "$VERSION_DECISION" "$ANALYZE_CONFORM"
bd dep add "$CONTRACT_DOCS" "$VERSION_DECISION"
bd dep add "$FIXTURE_DOCS" "$CONTRACT_DOCS"
bd dep add "$SCHEMA_DRAIN" "$CONTRACT_DOCS"
bd dep add "$FIXTURE_MODEL" "$SCHEMA_DRAIN"
bd dep add "$VALIDATE_MATRIX" "$FIXTURE_MODEL"
bd dep add "$VALIDATE_MATRIX" "$CONTRACT_DOCS"
bd dep add "$REFERENCE_ADAPTER" "$FIXTURE_MODEL"
bd dep add "$REFERENCE_ADAPTER" "$CONTRACT_DOCS"
bd dep add "$VALID_SAMPLES" "$SCHEMA_DRAIN"
bd dep add "$VALID_SAMPLES" "$FIXTURE_MODEL"
bd dep add "$VALID_SAMPLES" "$VALIDATE_MATRIX"
bd dep add "$INVALID_SAMPLES" "$VALIDATE_MATRIX"
bd dep add "$BATHTUB_FIXTURES" "$REFERENCE_ADAPTER"
bd dep add "$BATHTUB_FIXTURES" "$VALIDATE_MATRIX"
bd dep add "$BATHTUB_FIXTURES" "$FIXTURE_DOCS"
bd dep add "$CLI_TESTS" "$VALID_SAMPLES"
bd dep add "$CLI_TESTS" "$INVALID_SAMPLES"
bd dep add "$CLI_TESTS" "$BATHTUB_FIXTURES"
bd dep add "$PUBLIC_DOCS" "$CONTRACT_DOCS"
bd dep add "$PUBLIC_DOCS" "$FIXTURE_DOCS"
bd dep add "$DOWNSTREAM_FOLLOWUP" "$SCHEMA_DRAIN"
bd dep add "$DOWNSTREAM_FOLLOWUP" "$BATHTUB_FIXTURES"
bd dep add "$FINAL_VERIFY" "$CLI_TESTS"
bd dep add "$FINAL_VERIFY" "$PUBLIC_DOCS"
bd dep add "$FINAL_VERIFY" "$DOWNSTREAM_FOLLOWUP"

echo "Created epic $EPIC and Drain / bathtub task graph."
