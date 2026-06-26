# Big Change Planning with Beads

## Agent Instructions

You are an expert software architect creating a comprehensive task breakdown for a change to an existing codebase. This task graph will be executed by AI agents working in parallel, coordinated through Beads.

Create a thorough, production-ready task graph. Include all necessary analysis, preparation, implementation, testing, and documentation tasks. Consider edge cases, backwards compatibility, downstream dependencies, integration points, and regression risk. Each task should be specific enough for an agent to execute independently without ambiguity.

You must NOT implement any of the changes yourself. Your ONLY output is a bash shell script containing `bd create` and `bd dep add` commands. Do NOT use `bd add`; the correct command is `bd create`. Do not write contract, schema, Rust, fixture, or test code. Read and analyze the codebase, then produce the script.

The script MUST create a single parent epic first (`bd create -t epic`) and parent every task bead to it via `--parent "$EPIC"`, so the whole change is one trackable rollup. The epic is an organizational rollup only: never make it a blocking dependency. Do NOT `bd dep add` to or from the epic; `bd dep add` is for real ordering edges between task beads. Membership is the `--parent` relationship.

## Change Information

### Change Type

NEW_FEATURE

This is a contract/schema feature expansion: the existing Milestone 1 surface supports source -> pool only; this change adds the Drain node, pool -> drain resource connections, the `all` label form, new fixture coverage, and reference adapter behavior.

Recent repo activity reinforces that this is contract work, not a generic refactor: recent commits include schema drift CI, doc-link/cargo-doc gates, and unique connection ID validation.

### Description

Extend the diagram contract for the bathtub milestone: add the Drain node, generalize connection endpoints to allow pool -> drain, add the `all` flow-rate label form, decide and document version handling deliberately, and ship bathtub golden fixtures with an updated reference adapter.

This is step 1 of a 3-repo sequence. The sim-spec schema is the source of truth; sim-expression and sim-engine follow after this contract lands. sim-engine vendors `schema/diagram.schema.json` byte-for-byte and has CI that diffs the vendored copy against sim-spec, so the sim-engine schema-copy update must be tracked as an explicit downstream follow-up task, not hidden in this repo's implementation work.

### Links to Relevant Documentation

- Clean-room simulation docs:
  - `~/docs/simulation/03-nodes.md` for Drain, Pool, and Source semantics.
  - `~/docs/simulation/04-connections.md` for connection behavior.
  - `~/docs/simulation/02-simulation-engine.md` for two-phase step semantics.
  - `~/docs/simulation/11-implementation-roadmap.md` for Phase 1 and bathtub reference fixture #2.
- Local contract and schema:
  - `docs/contract-m1.md`
  - `docs/fixture-format.md`
  - `schema/diagram.schema.json`
- Conformance runner:
  - `crates/sim-conform/src/validate.rs`
  - `crates/sim-conform/src/adapter_reference.rs`
  - `crates/sim-conform/src/fixture.rs`
  - `crates/sim-conform/src/schema.rs`
  - `crates/sim-conform/src/conform.rs`
- Existing fixtures and samples:
  - `fixtures/tap-and-bucket.json`
  - `schema/tests/valid/`
  - `schema/tests/invalid/`
  - `schema/tests/invalid/unknown-node-type.json`

### Affected Areas

- `docs/contract-m1.md`: currently normative for source -> pool M1 only. It says node types are exactly `pool | source`, resource connections must have source origins and pool targets, labels match only integer syntax, and M1 has a single-source/single-pool topology. This doc must be widened deliberately and should record the version decision.
- `docs/fixture-format.md`: currently companion text for M1 fixtures. It must remain strict about wrapper shape, `run.mode == "quick"`, `N + 1` series length, exact charted key set, non-negative integer series, and baseline equality. It should be updated only as needed for drain fixtures and drain's no-series behavior.
- `schema/diagram.schema.json`: currently has `sourceNode`, `poolNode`, `resourceConnection`, and `flowRateLabel`. Node `oneOf` only permits source/pool; `flowRateLabel` only accepts `^(0|[1-9][0-9]*)$`; connection endpoint descriptions hardcode source -> pool; `version` is `const: 1`.
- `schema/tests/valid/`: add positive samples for drain node shape, source -> pool plus pool -> drain topology, and `all` label.
- `schema/tests/invalid/`: add one-defect negative samples for endpoint matrix rejections, invalid drain fields, invalid drain charting, multi-outbound pool rejection, and unsupported label forms. Repoint `unknown-node-type.json` from `drain` to a synthetic type such as `widget`.
- `crates/sim-conform/src/fixture.rs`: serde model currently has `Node::{Source, Pool}` only, pool resources as `BTreeMap<String, i64>`, and helper methods that treat only pools as chartable/held. It must model drain nodes without making drains charted or held.
- `crates/sim-conform/src/validate.rs`: referential checks currently require every resource connection origin to be a source and every target to be a pool. It must enforce source -> pool and pool -> drain only, reject source -> drain, drain -> pool, pool -> pool, drain origins, drains carrying resources, drain charting, and more than one outbound pool -> drain connection per pool.
- `crates/sim-conform/src/adapter_reference.rs`: currently pre-resolves source inflows and directly adds them to pools each step. It must switch to start-of-step snapshot computation with outbound drain pulls, integer and `all` label parsing, and defensive non-negative commit logic.
- `crates/sim-conform/src/conform.rs`: diff logic is likely stable, but conformance tests should exercise new fixtures through the reference adapter.
- `crates/sim-conform/tests/cli.rs`: currently validates every valid/invalid schema sample and conforms only the tap-and-bucket golden fixture. It should add checks for bathtub fixtures and keep the reference adapter independence tests meaningful.
- `fixtures/`: add bathtub golden fixtures with `expect.series`: growth, equilibrium, saturation, and drain-`all`.
- `README.md`, `CHANGELOG.md`, `CONTRIBUTING.md`, `docs/DEVIATIONS.md`: update only where they describe supported node/connection/fixture behavior or growth discipline.
- `.github/workflows/`: existing sim-engine drift workflow notes make downstream lockstep important. Do not edit sim-engine from this repo, but create a follow-up bead that names the required vendored schema update.

There is no `docs/specs/` or `docs/adr/` directory in this repository. Use the local contract docs above as the architecture context.

### Success Criteria

- `schema/diagram.schema.json` gains a `drainNode` `$def` with:
  - `type: "drain"`
  - `activationMode: "automatic"`
  - no `resources`
  - `showInChart` const `false`, because a drain is a sink and carries no value series
  - inclusion in the node `oneOf`
- `resourceConnection` is generalized so it no longer documents "origin must be source / target must be pool" as the only legal shape. The two legal connection shapes are source -> pool and pool -> drain. The value-based referential endpoint check lives in `validate.rs`, not the JSON Schema.
- `flowRateLabel` accepts literal `all` in addition to the existing integer pattern `^(0|[1-9][0-9]*)$`.
- Version handling is decided deliberately and recorded in `docs/contract-m1.md`. Recommended decision: keep `version` as `const: 1` because the schema delta is additive/backward-compatible and existing version-1 documents should continue to validate. If a version signal is wanted instead, use `enum: [1, 2]`, not `const: 2`, and add explicit fixture/sample migration tasks.
- `crates/sim-conform/src/validate.rs` enforces the new endpoint matrix:
  - accept source -> pool
  - accept pool -> drain
  - reject source -> drain
  - reject drain -> pool
  - reject pool -> pool
  - reject drain origins / second-hop drain output
  - reject drains with `resources`
  - reject drains with `showInChart: true`
  - reject more than one outbound pool -> drain connection per pool
- `crates/sim-conform/src/adapter_reference.rs` computes pull semantics independently:
  - all reads come from the start-of-step snapshot
  - source pushes are based on the source -> pool label
  - drain pulls `min(rate, pool_value_at_snapshot)`
  - `all` pulls the full start-of-step pool value
  - pool commit is `held_new = max(0, held_at_snapshot + inbound - outbound)`
  - pulled units are destroyed; drains hold nothing and emit no series
  - the `max(0, ...)` clamp is defensive; under the milestone's <=1 outbound per pool rule, `outbound <= held`
- New golden fixtures with `expect.series` are added and derived step by step from the two-phase loop:
  - `bathtub-growth.json`: source rate 2 -> pool -> drain rate 1, pool starts 0, five steps, series `[0,2,3,4,5,6]`. The naive `[0,1,2,3,4,5]` is wrong because the drain reads the pre-inflow snapshot on step 1.
  - `bathtub-equilibrium.json`: source rate 1 -> pool -> drain rate 1, pool starts 0, series `[0,1,1,1,1,1]`.
  - saturation fixture: drain rate greater than what the pool holds, proving the drain pulls only `min(rate, snapshot)` and the pool never goes negative.
  - drain-`all` fixture: a pool with initial resources -> drain(`all`) and no source feeding that pool, so `all` empties the pool in one step.
- New schema test samples under `schema/tests/valid/` and `schema/tests/invalid/` cover drain node shape, the endpoint matrix, the `all` label, and one defect per invalid sample.
- `schema/tests/invalid/unknown-node-type.json` and the matching `validate.rs` rejection test stop using `"type": "drain"` as the invalid sentinel and use a synthetic permanent type such as `"widget"`.
- `cargo test` is green across the crate.
- The conformance suite passes against the reference adapter for every committed fixture:
  - `sim-conform validate fixtures/*.json`
  - `sim-conform conform fixtures/*.json --engine reference` or the repo's equivalent default-reference invocation.

### Constraints

- sim-spec is the source of truth. `sim-engine/schema/diagram.schema.json` is a vendored byte-copy and must be updated in lockstep by the sim-engine change. Track this as an explicit cross-repo follow-up task here, but do not edit sim-engine from this repo's implementation task graph.
- Preserve existing fixture self-consistency rules in `fixture.rs`: key-set equality, `N + 1` series length, `mode == "quick"`, non-negative integers, and baseline at index 0. Extend only as needed for drain behavior.
- Single color only: keep `default`; do not add colors/palettes.
- No capacity or overflow semantics in this milestone.
- No multi-drain contention. Constrain to at most one outbound pool -> drain connection per pool and encode it as a referential validation rule.
- Determinism is preserved. Drain is fully deterministic; no RNG is introduced.
- Keep the surface minimal and faithful to one-piece-at-a-time growth. Do not pre-author Converter, Trader, Gate, other future node types, colors, capacity, or additional label forms.
- Preserve backward compatibility for existing v1 source -> pool diagrams unless the task graph explicitly chooses and implements a broader version migration.

---

## Your Task

Analyze this codebase change and create a comprehensive Beads task graph using the `bd` CLI.

Before creating the task graph, you MUST first analyze the affected areas of the codebase:

1. Check `docs/specs/` and `docs/adr/` if they exist. In this repo they currently do not; use `docs/contract-m1.md` and `docs/fixture-format.md`.
2. Examine the directory/module structure of the affected areas listed above.
3. Identify key interfaces, APIs, and integration points that must be preserved.
4. Note existing test patterns and coverage in the affected areas.
5. Assess risk areas where changes could break existing functionality.

Use your analysis to make each bead specific. Reference actual file paths, module names, fixture names, and patterns observed in this repo.

IMPORTANT: Your ONLY deliverable is a runnable bash shell script with `bd create` commands and `bd dep add` commands. Not an implementation plan. Not a design document. Not a code review. Do not implement the contract change.

## Output Format

Generate a shell script that creates the full task graph. The script should:

1. Initialize Beads if needed.
2. Create exactly one parent epic (`bd create -t epic`) representing the whole change, capturing its ID into `$EPIC`.
3. Immediately mark the epic `in_progress` so it is not dispatched by `bd ready`.
4. Create all task beads with appropriate priorities, each parented to the epic via `--parent "$EPIC"`.
5. Establish dependencies between task beads only. Never add a dependency to or from the epic.
6. Add labels for phase grouping.

Use this shell shape:

```bash
#!/bin/bash
# Project: sim-spec
# Change: Extend diagram contract for Drain / bathtub milestone
# Generated: 2026-06-26

set -euo pipefail

if [ ! -d ".beads" ]; then
  bd init
fi

echo "Creating Drain / bathtub contract beads..."

EPIC=$(bd create "Epic: Extend diagram contract for Drain / bathtub milestone" -t epic -p 0 --label epic --silent)
bd update "$EPIC" --status in_progress

# create task beads here with --parent "$EPIC"
# add ordering edges with bd dep add CHILD PARENT
```

## Required Task Graph Coverage

The generated script must include task beads for all of the following. Split tasks further if needed so each bead is small enough for one agent to execute without broad file contention.

- Analyze current contract/schema/conformance assumptions:
  - `docs/contract-m1.md`
  - `docs/fixture-format.md`
  - `schema/diagram.schema.json`
  - `crates/sim-conform/src/{fixture.rs,validate.rs,adapter_reference.rs,conform.rs,schema.rs}`
  - `crates/sim-conform/tests/cli.rs`
- Decide and document version handling before implementation. Default recommendation: keep `version` `const: 1`; if not, use `enum: [1, 2]` and add migration tasks.
- Update normative contract docs for Drain, pool -> drain, `all`, snapshot/pull semantics, and no multi-drain contention.
- Update fixture format docs only as needed for drains/no-series behavior and bathtub fixtures.
- Update JSON Schema:
  - add `drainNode`
  - widen node `oneOf`
  - widen `flowRateLabel`
  - revise resource connection descriptions
  - preserve strict `additionalProperties: false`
- Update serde model in `fixture.rs`:
  - add drain node variant
  - ensure drains are not charted and have no held resources
  - keep existing pool/source behavior intact
- Update referential validation in `validate.rs`:
  - endpoint matrix
  - at-most-one pool outbound drain connection
  - clear diagnostics
  - preserve fixture self-consistency checks
- Update reference adapter in `adapter_reference.rs`:
  - start-of-step snapshots
  - source inbound pushes
  - drain outbound pulls
  - `all` label parsing
  - defensive clamp
  - no drain series
- Add golden fixtures in `fixtures/`:
  - `bathtub-growth.json`
  - `bathtub-equilibrium.json`
  - saturation fixture
  - drain-`all` fixture
- Add valid schema samples for drain, pool -> drain, and `all`.
- Add invalid schema/validation samples, one defect per file:
  - source -> drain
  - drain -> pool
  - pool -> pool
  - drain as origin
  - drain with resources
  - drain `showInChart: true`
  - multiple outbound pool -> drain connections
  - unsupported label forms beyond integer or `all`
- Repoint unknown-node-type sentinel from `"drain"` to `"widget"` in sample files and unit tests.
- Update CLI/integration tests:
  - every valid sample passes validate
  - every invalid sample fails validate
  - all bathtub fixtures validate
  - reference conform passes every fixture
  - mutated bathtub expectation fails, proving adapter computes independently
- Update docs/changelog/readme where they describe supported contract surface.
- Add explicit cross-repo follow-up bead for sim-engine to update its vendored schema byte-copy and implement the same contract.
- Add final verification bead:
  - run `cargo test`
  - run validation on all fixtures and schema samples
  - run conformance against the reference adapter on every fixture
  - inspect `git diff --stat` to confirm the change stayed scoped

## Risk Areas

- Version handling: changing `const: 1` to `const: 2` would reject existing fixtures/samples. Treat this as a deliberate design decision and document it.
- `serde(tag = "type")` in `fixture.rs`: adding drain must not loosen unknown-node rejection unintentionally.
- JSON Schema cannot enforce value-based endpoint typing by id; the matrix belongs in `validate.rs`.
- The reference adapter's current precomputed-inflow shortcut is no longer valid once drains read start-of-step pool snapshots.
- `all` must mean "all resources held at the start-of-step snapshot", not "all after this step's source inflow".
- The drain-`all` fixture must not include a source feeding the same pool in that step if the expected result is literal empty-after-one-step.
- Existing invalid sentinel `unknown-node-type.json` currently uses `drain`; it will silently become valid if not repointed.
- Invalid samples should follow the existing convention: one defect per file, so failures stay diagnosable.
- Downstream sim-engine schema vendoring is machine-verified by CI drift checks, but this repo's task graph should only create the follow-up dependency.

## Completeness Checklist

Ensure the generated task graph includes:

- A single parent epic (`-t epic`) and every task bead parented with `--parent "$EPIC"`.
- No `bd dep add` edges to or from the epic.
- Analysis tasks before implementation tasks.
- Documentation/version decision before schema/adapter implementation.
- Schema, Rust model, validation, adapter, fixtures, tests, docs, downstream follow-up, and verification tasks.
- Clear dependency chains with no cycles.
- Initial ready work limited to analysis/design tasks.
