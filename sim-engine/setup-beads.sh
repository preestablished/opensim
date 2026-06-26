#!/bin/bash
# Project: sim-engine — Milestone 1 (deterministic headless simulation core)
# Generated: 2026-06-26
#
# Deliverables (exactly these, nothing more):
#   (1) engine CORE — discrete time loop + two-phase (snapshot/commit) synchronous
#       step model per docs/simulation/02 (register/trigger/modifier phases are OUT
#       of M1 scope; the M1 pipeline is snapshot -> eligibility -> flow resolve+stage
#       -> commit -> record -> step-limit check)
#   (2) the node set the tap & bucket fixture needs: a `pool` and an automatic `source`
#   (3) an integer-rate `resource` connection whose flow-rate label is resolved by
#       CALLING sim-expression (do NOT write a label parser here)
#   (4) the conformance ADAPTER implementing sim-spec's JSON-in/JSON-out contract
#   plus tests, CI wiring (gated on sim-spec conformance), and the growth-discipline docs.
#
# Task-graph shape (normative, acyclic):
#   scaffold -> engine core (model + result + rng/env -> flow + nodes -> step loop)
#            -> conformance adapter -> CI + docs
#
# Override of the generic template: NO security/perf/deployment/WASM/extra-feature
# tasks. Do NOT add a second node type, a second label form, randomness behavior,
# capacity, colors beyond the implicit "default", or any engine behavior the tap &
# bucket fixture does not exercise. Grow one node type at a time in later milestones.
#
# Grounding (verified against the as-built sibling repos before authoring):
#   - sim-spec/docs/contract-m1.md   — frozen step-index convention, M1 step semantic,
#     pinned field-name table, and the frozen engine-adapter JSON contract.
#   - sim-spec/fixtures/tap-and-bucket.json — THE golden fixture; pool series [0,1,2,3,4,5].
#   - sim-spec/schema/diagram.schema.json   — validate input diagrams against this.
#   - sim-spec/crates/sim-conform           — the conformance runner CI drives; `--engine`
#     is a whitespace-split command, input {"diagram":..,"run":..} on stdin, output
#     {"series":{..}} on stdout, non-zero exit = conformance failure.
#   - sim-expression v0.1.0 public API (FROZEN): evaluate_flow_rate(label: &str,
#     env: &impl Environment, rng: &mut impl Rng) -> Result<i64, LabelError>; traits
#     Environment{ node_value(&str)->Option<f64>, default_die()->Option<u32> } and
#     Rng{ next_u64(&mut self)->u64 }. Path dep { path = "../sim-expression" }.

set -euo pipefail

# Initialize beads if needed (auto-detects the `sim-engine` prefix from the dir name)
if [ ! -d ".beads" ]; then
    bd init
fi

echo "Creating sim-engine M1 beads..."

# ========================================
# Parent epic — every task below is parented to it (--parent "$EPIC").
# The epic is an organizational rollup: it is NEVER given a blocking dep
# (no `bd dep add` to or from it) and is never dispatched as work itself.
# ========================================

EPIC=$(bd create "Epic: sim-engine M1 — deterministic headless simulation core" -t epic -p 0 \
  -d "Bootstrap Milestone 1 of sim-engine: the engine core (discrete time loop + two-phase snapshot/commit step model), a pool node, an automatic source node, an integer-rate resource connection resolved via sim-expression, and a JSON-in/JSON-out conformance adapter that makes sim-spec's tap & bucket golden fixture pass. CI is gated on sim-spec conformance. Minimal foundation only — no extra node types, randomness, label parser, WASM, perf, or security work." \
  --silent)
bd update "$EPIC" --status in_progress   # rollup, not dispatchable work — keep it out of `bd ready`

# ========================================
# Phase 1: Scaffold
# ========================================

SCAFFOLD=$(bd create "Scaffold engine library crate + adapter binary + path deps" \
  -d "Create the sim-engine repo skeleton. A native Rust LIBRARY crate (the engine) plus a small ADAPTER BINARY for the conformance contract — NO WASM, NO workspace at the opensim root (the siblings are standalone crates). Cargo.toml: [package] name=sim-engine, edition 2021; [lib] name=sim_engine (path src/lib.rs); a [[bin]] for the adapter (e.g. name=sim-engine-adapter, src/bin/adapter.rs). Dependencies: sim-expression = { path = \"../sim-expression\" } (v0.1.0), serde + serde_json (derive). Add rust-toolchain.toml (channel = \"stable\", matching the siblings), README.md (one paragraph: M1 = make the tap & bucket fixture pass; how to build/test/run the adapter), LICENSE (MIT, match siblings), .gitignore (/target, etc.). NO network/db/service/web deps. Acceptance: 'cargo build' compiles a placeholder lib + adapter bin; 'cargo test' runs (zero tests OK). File area: /Cargo.toml, /rust-toolchain.toml, /README.md, /LICENSE, /.gitignore, /src/lib.rs (placeholder), /src/bin/adapter.rs (placeholder)." \
  -p 0 -l prep -t task --silent --parent "$EPIC")

# ========================================
# Phase 2: Engine core — data model + result + rng/env foundations
# (the three foundations can proceed in parallel after scaffold)
# ========================================

MODEL=$(bd create "Diagram domain model (serde types) + JSON Schema validation on load" \
  -d "Define the Rust domain types for the diagram envelope, deserialized with serde, matching sim-spec/docs/contract-m1.md's pinned field-name table EXACTLY (names + casing). Diagram { version: u32 (=1), name: Option<String>, id: Option<String>, nodes: Vec<Node>, connections: Vec<Connection> }. Node { id: String, type: NodeType enum (\"pool\"|\"source\", serde rename), label: Option<String>, activationMode: Option<String> (\"automatic\"; required on source, omitted on pool), showInChart: Option<bool> defaulting to false, resources: Option<Resources> (pool only) }. Resources is a closed object with the single key \"default\": non-negative integer. Connection { id: String, kind: \"resource\" (const), originId: String, targetId: String, label: String }. Use serde deny_unknown_fields at every level to honor additionalProperties:false. Provide a load(json) that (a) validates the raw JSON against sim-spec's diagram.schema.json before constructing (embed it via include_str! from ../sim-spec/schema/diagram.schema.json, or vendor a copy under schema/ — note which), and (b) enforces the M1 endpoint rules not expressible/echoed in code: originId references a source, targetId references a pool, showInChart:true only on pools. Reject malformed diagrams with a typed error. Do NOT model any field, node type, or connection kind beyond the M1 subset. Acceptance: the canonical tap & bucket diagram deserializes; an unknown node type / dangling endpoint / fractional resource / showInChart-on-source is rejected. File area: src/model.rs, src/validate.rs." \
  -p 0 -l impl -t task --silent --parent "$EPIC")
bd dep add $MODEL $SCAFFOLD

RESULT=$(bd create "RunResult type matching docs/simulation/08 series shape" \
  -d "Define the RunResult type that the engine produces and the adapter serializes. Shape per docs/simulation/08 and the frozen adapter contract: series keyed by nodeId -> per-step integer array, i.e. series[nodeId][step]. Use a stable, deterministically-ordered map (e.g. BTreeMap<String, Vec<i64>>) so serialization order is reproducible. ONLY nodes with showInChart:true are recorded (M1: just the pool). Each recorded series has N+1 entries (indices 0..N) per the step-index convention. Provide a small recorder API the step loop uses to append each step's committed value, plus serde Serialize producing exactly {\"series\":{\"<nodeId>\":[..]}}. Integer-only values (i64, non-negative in M1). Acceptance: a RunResult with pool=[0,1,2,3,4,5] serializes to the contract's output JSON verbatim. File area: src/result.rs." \
  -p 1 -l impl -t task --silent --parent "$EPIC")
bd dep add $RESULT $SCAFFOLD

RNGENV=$(bd create "Seeded PRNG + Environment/Rng impls for sim-expression" \
  -d "Provide the sim-expression-facing injected interfaces and a seeded PRNG, all scaffolded now though M1's no-randomness fixture never draws from them. (1) A deterministic seeded PRNG implementing sim-expression's Rng trait (next_u64(&mut self) -> u64) seeded from run.seed, with a per-run reset so each run starts from an identical stream (later milestones inherit this). (2) An Environment impl (node_value(&str) -> Option<f64>, default_die() -> Option<u32>) backed by the current snapshot of node values; M1's fixed-integer label reads neither, so a minimal correct impl (node_value returns the snapshot value if known else None; default_die returns None) is sufficient. Do NOT add randomness behavior or expand the env beyond what the traits require. Acceptance: types implement the frozen sim-expression traits and compile against the path dep; same seed => identical next_u64 sequence; reset restores the initial stream. File area: src/rng.rs, src/env.rs." \
  -p 1 -l impl -t task --silent --parent "$EPIC")
bd dep add $RNGENV $SCAFFOLD

# ========================================
# Phase 3: Engine core — flow resolution, node behavior, step loop
# ========================================

FLOW=$(bd create "Flow-rate resolution via sim-expression (no local parser)" \
  -d "Resolve each resource connection's integer flow rate by CALLING sim_expression::evaluate_flow_rate(connection.label, &env, &mut rng) -> Result<i64, LabelError>. Do NOT parse labels here — sim-expression owns that seam. Map LabelError into the engine's typed error. M1 exercises only the plain non-negative-integer label form (e.g. \"1\"); pass the connection's label string through verbatim and use the returned i64 as the rate r. Wire the Environment + Rng from the rng/env task as the injected arguments (M1 reads neither, but the call site must already pass them so later forms slot in without a signature change). Acceptance: evaluate_flow_rate(\"1\", ..) yields 1 and feeds the step loop; a malformed label surfaces as an engine error, not a panic. File area: src/flow.rs." \
  -p 0 -l impl -t task --silent --parent "$EPIC")
bd dep add $FLOW $MODEL
bd dep add $FLOW $RNGENV

NODES=$(bd create "Pool + automatic source node behavior (push-out, integer hold)" \
  -d "Implement the two M1 node behaviors grounded in docs/simulation/03 (nodes) and 06 (flow modes) — do NOT invent a transfer rule. SOURCE: activationMode automatic => fires every executed step; push-out only with unlimited internal supply (never depletes, never stalls); for its one outgoing resource connection it emits exactly r units (the resolved flow rate) into the target during the step's stage phase. POOL: holds non-negative integer resources keyed by the implicit \"default\" color, starts at its initial resources[\"default\"] (0 for tap & bucket); a pool never fires and pushes nothing; its value = sum of per-color counts (= resources[\"default\"] in M1); at commit it gains the net inbound delivered this step (no capacity clamp in M1). Express these as the snapshot/stage/commit operations the step loop calls — keep node state separate from the step loop orchestration. Acceptance: a source staged against a pool, committed once, raises the pool by r; pool value reads as the default-color count. File area: src/nodes.rs." \
  -p 0 -l impl -t task --silent --parent "$EPIC")
bd dep add $NODES $MODEL

ENGINE=$(bd create "Two-phase step loop + run entry producing RunResult" \
  -d "Implement the discrete time loop and the M1 two-phase synchronous step model from docs/simulation/02, orchestrating the nodes + flow + result pieces. Public run(diagram, run_params) -> Result<RunResult, EngineError> entry on the library. Per-run: reset state (PRNG + node state) so a run is reproducible. STEP 0 = initial state, NO firing: record each showInChart node's baseline value (pool = initial resources[\"default\"]). For each executed step t in 1..=N: snapshot current node values -> determine eligibility (automatic nodes fire; M1 = the source) -> resolve each firing source's outgoing connection flow rate via the flow task and STAGE r units onto the target (reads come from the snapshot, writes are staged, never observed mid-step) -> COMMIT staged deltas into pool state -> RECORD each showInChart node's committed value -> step-limit check (terminate at N; M1 has no End Condition node). Result: each recorded series has exactly N+1 entries (indices 0..N). Determinism: identical output for any seed (M1 has no randomness — state this). Integer-only math. Acceptance: run(tap&bucket diagram, {mode:quick, seed:0, steps:5}) returns series { pool: [0,1,2,3,4,5] }. File area: src/engine.rs, src/lib.rs (re-export run)." \
  -p 0 -l impl -t task --silent --parent "$EPIC")
bd dep add $ENGINE $NODES
bd dep add $ENGINE $FLOW
bd dep add $ENGINE $RESULT
bd dep add $ENGINE $RNGENV

ENGINE_TESTS=$(bd create "Engine unit tests: tap & bucket, step-index, determinism" \
  -d "Add in-process cargo tests exercising the engine library directly (no adapter subprocess). Cases: (1) tap & bucket — run the canonical diagram with {mode:quick, seed:0, steps:5} and assert series == { pool: [0,1,2,3,4,5] }. (2) step-index convention — for run.steps=N the pool series length is exactly N+1 and series[0] is the pre-execution baseline (initial resources, here 0). (3) determinism / seed-independence — the same run with different seeds yields byte-identical series (M1 has no randomness). (4) only showInChart nodes are recorded — the source produces no series key. (5) a non-default initial pool count and/or flow rate other than 1 yields the expected linear ramp (proves the rule is implemented, not curve-fit to [0,1,2,3,4,5]). Acceptance: 'cargo test' green. File area: tests/engine.rs (or src/engine.rs #[cfg(test)])." \
  -p 1 -l testing -t task --silent --parent "$EPIC")
bd dep add $ENGINE_TESTS $ENGINE

# ========================================
# Phase 4: Conformance adapter (JSON-in/JSON-out)
# ========================================

ADAPTER=$(bd create "Conformance adapter binary (stdin diagram+run -> stdout series)" \
  -d "Implement the adapter binary that sim-spec's sim-conform drives over the FROZEN subprocess JSON boundary (sim-spec/docs/contract-m1.md §4). Read all of stdin as one JSON object {\"diagram\": <diagram>, \"run\": {\"mode\":\"quick\", \"seed\": <int>, \"steps\": <int>}} — the adapter NEVER receives 'expect'. Deserialize+validate the diagram via the model task, call the engine's run() with the run params, and write to stdout EXACTLY {\"series\": {\"<nodeId>\": number[]}} keyed by precisely the diagram's showInChart nodes (M1: just the pool), each array N+1 entries. Exit 0 on a well-formed success run; exit NON-ZERO (writing a diagnostic to stderr, NOT to stdout) on any malformed input, validation failure, or engine error so the runner surfaces it as a conformance failure. Do not echo expect (there is none). Keep the binary thin — all logic lives in the library. Acceptance: piping {diagram: tap&bucket, run:{mode:quick,seed:0,steps:5}} prints {\"series\":{\"pool\":[0,1,2,3,4,5]}} and exits 0; bad input exits non-zero. File area: src/bin/adapter.rs." \
  -p 0 -l impl -t task --silent --parent "$EPIC")
bd dep add $ADAPTER $ENGINE
bd dep add $ADAPTER $MODEL
bd dep add $ADAPTER $RESULT

ADAPTER_TESTS=$(bd create "Adapter subprocess round-trip tests" \
  -d "Add cargo integration tests that exercise the BUILT adapter binary over the real stdin/stdout boundary (use env!(\"CARGO_BIN_EXE_<bin-name>\") to locate it). Cases: (1) feed the canonical tap & bucket {diagram, run} on stdin and assert stdout parses to {\"series\":{\"pool\":[0,1,2,3,4,5]}} with exit 0 and the exact key-set (no source key). (2) malformed JSON / schema-invalid diagram / unknown node type => non-zero exit and nothing spurious on stdout. (3) seed-independence at the boundary — two seeds, identical stdout. Acceptance: 'cargo test' green including these subprocess tests. File area: tests/adapter.rs." \
  -p 1 -l testing -t task --silent --parent "$EPIC")
bd dep add $ADAPTER_TESTS $ADAPTER

# ========================================
# Phase 5: CI gate + growth-discipline docs
# ========================================

CI=$(bd create "CI: build + test + sim-spec conformance gate on every push" \
  -d "Add .github/workflows/ci.yml running on push/PR with the pinned stable toolchain. Steps: (1) cargo build, (2) cargo test (engine unit + adapter subprocess tests), (3) build the sim-conform runner from the sibling sim-spec repo (cargo build -p sim-conform, or run it via its manifest path) and invoke 'sim-conform conform <sim-spec tap-and-bucket fixture> --engine \"<path to the built sim-engine adapter binary>\"' — it must exit 0. A red conformance run BLOCKS merge. The job needs both repos checked out side-by-side (../sim-spec, ../sim-expression) to satisfy the path deps and locate the fixture; document/handle that layout in the workflow (e.g. checkout opensim mono-root or the three repos into sibling paths). NO network/db/service steps. Acceptance: workflow green on the committed engine + adapter; a deliberately broken engine (wrong series) turns the conform step red. File area: .github/workflows/ci.yml." \
  -p 1 -l impl -t task --silent --parent "$EPIC")
bd dep add $CI $ADAPTER
bd dep add $CI $ENGINE_TESTS
bd dep add $CI $ADAPTER_TESTS

CONTRIBUTING=$(bd create "CONTRIBUTING / architecture growth-discipline note + pinned sim-expression API version" \
  -d "Add CONTRIBUTING.md (or docs/architecture.md) capturing the growth discipline and M1 architecture. State: (1) node types grow ONE at a time, in lockstep with sim-spec (do not pre-build node types the schema cannot yet express); label forms grow in lockstep with sim-expression (do not pre-build label forms the evaluator does not yet support). (2) Record that M1 depends on sim-expression v0.1.0 and names the FROZEN public API it consumes — evaluate_flow_rate + the Environment and Rng traits; renaming any is a coordinated breaking change. (3) Summarize the M1 architecture: library engine (two-phase snapshot/commit step loop, step-index convention, RunResult series[nodeId][step]) + a thin JSON-in/JSON-out adapter; conformance against sim-spec is the merge gate. (4) Note (forward-looking only, no work now) that when a WASM build later lands, native and WASM must build from one codebase and bit-match. Acceptance: note present and consistent with sim-spec/docs/contract-m1.md and the sim-expression frozen API. File area: CONTRIBUTING.md (or docs/architecture.md)." \
  -p 2 -l docs -t task --silent --parent "$EPIC")
bd dep add $CONTRIBUTING $SCAFFOLD

echo ""
echo "sim-engine M1 bead graph created. View with:"
echo "  bd ready    # unblocked tasks (should surface: Scaffold engine library crate ...)"
echo "  bd dep tree # dependency tree under the epic"
echo "  bd children $EPIC"
