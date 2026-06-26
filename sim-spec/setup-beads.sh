#!/bin/bash
# Project: sim-spec — Milestone 1 (language-neutral contract)
# Generated: 2026-06-25
#
# Deliverables (exactly three, nothing more):
#   (1) minimal diagram JSON Schema (pool, source, resource connection, integer label string)
#   (2) "tap & bucket" golden fixture + the fixture file format
#   (3) thin Rust conformance runner + the engine-adapter JSON contract (with reference adapter)
#
# Task-graph shape (normative):
#   scaffold -> contract note -> schema -> (fixtures + runner/adapter) -> CI + docs
#
# Override of generic template: NO security/perf/deployment/extra-feature tasks.
# Do not pre-author schema for unbuilt node types. Grow one node type at a time.

set -euo pipefail

# Initialize beads if needed
if [ ! -d ".beads" ]; then
    bd init
fi

echo "Creating sim-spec M1 beads..."

# ========================================
# Phase 1: Scaffold
# ========================================

SCAFFOLD=$(bd create "Scaffold Cargo workspace + repo hygiene" \
  -d "Create the repo skeleton for sim-spec M1. Cargo workspace at repo root (Cargo.toml [workspace]) with one member crate for the conformance runner (e.g. crates/sim-conform). Add repo hygiene: README.md (one-paragraph statement of the three M1 deliverables + how to build/run), LICENSE, .gitignore (Rust /target, etc.). NO web/runtime/service/db/network deps. Files: /Cargo.toml, /crates/sim-conform/Cargo.toml, /crates/sim-conform/src/main.rs (placeholder), /README.md, /LICENSE, /.gitignore. Acceptance: 'cargo build' succeeds on an empty placeholder binary." \
  -p 0 -l prep -t task --silent)

# ========================================
# Phase 2: Contract note (early foundation — INPUT to schema/fixtures/adapter, NOT docs-phase output)
# ========================================

CONTRACT=$(bd create "Write M1 contract note (step convention, step semantic, field table, adapter JSON)" \
  -d "Author docs/contract-m1.md — the normative inputs the schema, fixtures, and reference adapter are written AGAINST. Must contain, written down explicitly: (1) STEP-INDEX CONVENTION: step 0 = initial state (no firing); step 1 = first executed step; for run.steps=N each series has N+1 entries (indices 0..N). (2) NORMATIVE M1 STEP SEMANTIC: step 0 records initial held resources; for each executed step t>=1 every node with activationMode 'automatic' fires; a firing 'source' emits its outgoing resource connection's integer flow-rate r units into the target; a 'pool' value at t = value at t-1 + net inbound this step, no capacity limit. (3) FIELD-NAME TABLE pinned from doc 10: node fields id/type/label/activationMode/showInChart; pool field 'resources' (object keyed by default color id, e.g. {\"default\":0}); connection fields kind/originId/targetId/label. (4) ENGINE-ADAPTER JSON CONTRACT (freeze now): adapter stdin = {\"diagram\":<diagram>,\"run\":{\"mode\":\"quick\",\"seed\":<int>,\"steps\":<int>}} passed verbatim, adapter NEVER receives 'expect'; adapter stdout = {\"series\":{\"<nodeId>\":number[]}} keyed by exactly the diagram's showInChart nodes, each array N+1 entries. State determinism: M1 has no randomness, seed recorded but does not affect output. Source defaults to automatic (doc 03)." \
  -p 0 -l prep -t task --silent)
bd dep add $CONTRACT $SCAFFOLD

# ========================================
# Phase 3: Schema
# ========================================

SCHEMA=$(bd create "Author minimal diagram JSON Schema (draft 2020-12)" \
  -d "Create schema/diagram.schema.json (JSON Schema draft 2020-12) — the contract, as data. Surface (M1 only, no more): NODE carries id, type (enum 'pool'|'source' ONLY), label (display name string), activationMode (allow 'automatic'), showInChart (boolean). POOL additionally carries resources: object keyed by default color id with non-negative-integer values (e.g. {\"default\":0}); reject fractional/negative. RESOURCE CONNECTION carries id, kind (const 'resource'), originId, targetId, and flow-rate label as a JSON STRING constrained to non-negative-integer syntax pattern ^(0|[1-9][0-9]*)$ (NOT a JSON number — reserves the sim-expression seam). Endpoint constraint (M1): originId must reference a 'source', targetId must reference a 'pool' (enforce in schema where feasible; cross-reference resolution + showInChart-on-source rejection may be deferred to the validate rules in the runner — document which is where). showInChart:true permitted only on 'pool' nodes; a 'source' must not carry showInChart:true. Integer-only resources/rates everywhere. Do NOT pre-author drains/gates/converters/registers/queues/state-connections/colors/dice/intervals/percentages. Acceptance: tap&bucket diagram validates; the negative cases in the schema-tests bead fail. Match field names exactly to the contract note's field table." \
  -p 0 -l impl -t task --silent)
bd dep add $SCHEMA $CONTRACT

SCHEMA_TESTS=$(bd create "Schema negative + round-trip validation tests" \
  -d "Add tests proving the schema rejects malformed diagrams and accepts the canonical one. Negative cases (must fail validation): unknown node type; dangling originId/targetId; fractional initial resources; fractional/negative flow rate; flow-rate label as a JSON number instead of integer-syntax string; missing required fields; showInChart:true on a 'source'; resource connection with originId not a source or targetId not a pool. Positive: the tap&bucket diagram validates. Place as test data under schema/tests/ (valid/ and invalid/ diagram fixtures) consumable by the runner's validate command and/or a cargo test. Acceptance: every invalid/ sample fails validate, every valid/ sample passes." \
  -p 1 -l testing -t task --silent)
bd dep add $SCHEMA_TESTS $SCHEMA

# ========================================
# Phase 4: Fixtures + runner/adapter (parallel after schema + contract)
# ========================================

FIXTURE_FORMAT=$(bd create "Define fixture file format + JSON shape doc" \
  -d "Define and document the fixture file format in docs/fixture-format.md (cross-reference the contract note). Shape: { name, description, diagram, run:{ mode, seed, steps }, expect:{ series:{ <nodeId>: number[] } } }. run.mode for M1 is only 'quick' (headless single deterministic play). run.steps = N executed steps; each series has N+1 entries (step-0 baseline + one per executed step). expect.series keys EXACTLY the diagram's showInChart nodes — no more, no less. Series are per-step non-negative integer arrays following the step-0-baseline convention. This is the same key-set a conforming adapter must emit and that conform diffs strictly. Acceptance: doc enumerates every field and references the step-index convention + adapter JSON contract." \
  -p 0 -l prep -t task --silent)
bd dep add $FIXTURE_FORMAT $CONTRACT

FIXTURE_TAPBUCKET=$(bd create "Author tap & bucket golden fixture" \
  -d "Create fixtures/tap-and-bucket.json — THE golden reference. Diagram: a 'source' (activationMode automatic, one outgoing resource connection with flow-rate label \"1\") feeding a 'pool' that starts at resources {\"default\":0} and sets showInChart:true. run = { mode:\"quick\", seed:0, steps:5 }. expect.series keys exactly the pool node (source has no series) with the EXACT array [0,1,2,3,4,5] (6 entries = N+1). This concrete N and array are normative — do not change them. Acceptance: 'validate' passes on this fixture; 'conform' with the reference adapter reproduces [0,1,2,3,4,5] exactly." \
  -p 0 -l impl -t task --silent)
bd dep add $FIXTURE_TAPBUCKET $SCHEMA
bd dep add $FIXTURE_TAPBUCKET $FIXTURE_FORMAT

RUNNER_SCAFFOLD=$(bd create "Scaffold Rust conformance runner CLI (clap subcommands)" \
  -d "Build the thin Rust CLI skeleton in crates/sim-conform: subcommands 'validate <fixture-or-diagram>' and 'conform <fixtures...> --engine <adapter>'. Wire arg parsing (clap), exit-code discipline (non-zero on violation/mismatch), and module layout (schema validation, fixture model, adapter boundary). Keep it thin — this crate is the contract surface, intended for the future sim-engine repo to consume as a dev-dependency / invoke in CI. Acceptance: 'sim-conform --help' lists both subcommands; both are stubs returning success on no-op. File area: crates/sim-conform/src/**." \
  -p 0 -l impl -t task --silent)
bd dep add $RUNNER_SCAFFOLD $CONTRACT
bd dep add $RUNNER_SCAFFOLD $SCAFFOLD

VALIDATE_CMD=$(bd create "Implement 'validate' command (schema + fixture self-consistency)" \
  -d "Implement 'validate <fixture-or-diagram>' — the no-engine-wired mode: NO behavioral simulation, does NOT diff expect; only proves the fixture/diagram is well-formed and internally consistent; non-zero exit on violation. (a) Validate diagram against schema/diagram.schema.json including endpoint-type + showInChart-on-source rules not expressible purely in JSON Schema. (b) Enforce fixture self-consistency rules: (1) every key in expect.series references a node that exists in diagram.nodes AND has showInChart:true; (2) each series array length == run.steps + 1; (3) run.mode == 'quick'; (4) every series value is a non-negative integer; (5) series[i][0] equals that node's initial held-resource count (step-0 baseline). Acceptance: passes on tap&bucket; fails on each schema-tests invalid sample and on a fixture that violates any of the 5 rules. File area: crates/sim-conform/src/validate*." \
  -p 0 -l impl -t task --silent)
bd dep add $VALIDATE_CMD $RUNNER_SCAFFOLD
bd dep add $VALIDATE_CMD $SCHEMA
bd dep add $VALIDATE_CMD $FIXTURE_FORMAT

ADAPTER_IFACE=$(bd create "Define engine-adapter interface (Rust trait + subprocess JSON boundary)" \
  -d "Implement the engine-adapter boundary per the frozen contract: a subprocess CLI boundary (JSON-in via stdin, JSON-out via stdout, so an engine in ANY language can be tested) AND an in-process Rust trait mirroring the same shapes. Input given to an adapter: {\"diagram\":<diagram>,\"run\":{\"mode\":\"quick\",\"seed\":<int>,\"steps\":<int>}} (verbatim fixture diagram+run; adapter NEVER receives expect). Output expected from an adapter: {\"series\":{\"<nodeId>\":number[]}} keyed by exactly the diagram's showInChart nodes, each array N+1 entries (indices 0..run.steps). Provide both an external-process adapter invoker (--engine <path>) and the trait for built-in adapters. Acceptance: a trivial echo-less round trip compiles; trait + subprocess paths share one serde-defined input/output type. File area: crates/sim-conform/src/adapter*." \
  -p 0 -l impl -t task --silent)
bd dep add $ADAPTER_IFACE $RUNNER_SCAFFOLD
bd dep add $ADAPTER_IFACE $CONTRACT

REF_ADAPTER=$(bd create "Implement built-in reference adapter (M1 step semantic)" \
  -d "Implement the built-in reference adapter so 'conform' is runnable TODAY before sim-engine exists. It INDEPENDENTLY computes series from the diagram by applying the normative M1 step semantic from the contract note: step 0 = initial held resources; for each executed step t>=1, every automatic node fires; a firing source emits its outgoing resource connection's integer flow-rate r into the target pool; pool value at t = value at t-1 + net inbound, no capacity limit. It must NEVER read or echo expect (a green conform must be a real check, not a tautology). Output exactly {\"series\":{...}} keyed by the diagram's showInChart nodes. Acceptance: on tap&bucket it emits {pool:[0,1,2,3,4,5]} computed from the diagram alone. File area: crates/sim-conform/src/adapter_reference*." \
  -p 0 -l impl -t task --silent)
bd dep add $REF_ADAPTER $ADAPTER_IFACE
bd dep add $REF_ADAPTER $CONTRACT

CONFORM_CMD=$(bd create "Implement 'conform' command (run adapter, exact key-set-strict diff)" \
  -d "Implement 'conform <fixtures...> --engine <adapter>' (default engine = built-in reference adapter). For each fixture: pass diagram+run to the adapter, capture {\"series\":...}, diff against expect.series. The diff is EXACT (no tolerance) and KEY-SET-STRICT: adapter output key-set must equal expect.series key-set — any extra/missing nodeId, or any differing value or length, is a conformance failure with non-zero exit. Acceptance: green on tap&bucket with the reference adapter; red (non-zero) on a deliberately wrong adapter and on a fixture whose expect is mutated. File area: crates/sim-conform/src/conform*." \
  -p 0 -l impl -t task --silent)
bd dep add $CONFORM_CMD $ADAPTER_IFACE
bd dep add $CONFORM_CMD $REF_ADAPTER
bd dep add $CONFORM_CMD $FIXTURE_FORMAT

RUNNER_TESTS=$(bd create "Runner tests: validate + conform (positive and negative)" \
  -d "Add cargo tests for the runner. validate: passes on tap&bucket; fails on each schema invalid sample and on fixtures violating each of the 5 self-consistency rules (one targeted fixture per rule). conform: green on tap&bucket with reference adapter; detects mismatch when expect is mutated, when a series length is wrong, and when key-sets differ (extra/missing nodeId). Prove the reference adapter does NOT read expect (e.g. conform stays green after blanking expect is NOT a valid test — instead assert the adapter's computed output equals the independently-known [0,1,2,3,4,5]). Acceptance: 'cargo test' green. File area: crates/sim-conform/tests/**." \
  -p 1 -l testing -t task --silent)
bd dep add $RUNNER_TESTS $VALIDATE_CMD
bd dep add $RUNNER_TESTS $CONFORM_CMD
bd dep add $RUNNER_TESTS $SCHEMA_TESTS

# ========================================
# Phase 5: CI + docs
# ========================================

CI=$(bd create "CI gate: validate all fixtures + conform with reference adapter on every push" \
  -d "Add CI (GitHub Actions or equivalent) at .github/workflows/ci.yml: on push/PR, cargo build + cargo test, then run 'sim-conform validate' over all fixtures and 'sim-conform conform' with the built-in reference adapter. A red conformance run BLOCKS merge. Acceptance: workflow green on the committed tap&bucket fixture; a deliberately broken fixture turns it red." \
  -p 1 -l impl -t task --silent)
bd dep add $CI $CONFORM_CMD
bd dep add $CI $VALIDATE_CMD
bd dep add $CI $FIXTURE_TAPBUCKET
bd dep add $CI $RUNNER_TESTS

CHANGELOG=$(bd create "Establish schema/behavior changelog" \
  -d "Create CHANGELOG.md owned by sim-spec for schema + behavior changes. Seed it with the M1 entry (initial schema: pool/source/resource-connection with integer-syntax-string flow-rate label; tap&bucket golden fixture; step-index convention). Document the rule: future schema/behavior changes require a deliberate fixture update + a changelog entry. Acceptance: CHANGELOG.md present with the M1 entry and the update-discipline note." \
  -p 2 -l docs -t task --silent)
bd dep add $CHANGELOG $SCHEMA

CONTRIBUTING=$(bd create "CONTRIBUTING / growth-discipline architecture note" \
  -d "Add CONTRIBUTING.md (or docs/architecture.md) stating the growth discipline: schema and fixtures grow ONE node type at a time, in lockstep with the engine implementing them, so the conformance suite is always green and always meaningful. Summarize the repo's role (schema + data + thin runner; the foundation everything else is tested against) and the validate-vs-conform split. Acceptance: note present and consistent with the contract note." \
  -p 2 -l docs -t task --silent)
bd dep add $CONTRIBUTING $SCAFFOLD

RECONCILE=$(bd create "Reconcile repos/index.html with the runner-in-sim-spec deviation" \
  -d "Update the repository catalog (docs/.../repos/index.html sim-spec entry) to reflect the deliberate deviation: the conformance runner + reference adapter live in sim-spec (not split out), so 'conform' is runnable today before sim-engine exists. Note that sim-engine's first milestone is literally 'implement an adapter that makes the tap & bucket fixture pass'. Acceptance: catalog entry matches the as-built responsibilities." \
  -p 3 -l docs -t task --silent)
bd dep add $RECONCILE $CONTRACT

echo ""
echo "sim-spec M1 bead graph created. View with:"
echo "  bd ready    # unblocked tasks (should surface: Scaffold Cargo workspace)"
echo "  bd graph    # dependency graph"
