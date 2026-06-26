# Project Planning with Beads

## Agent Instructions

You are an expert software architect creating a comprehensive task breakdown. This task graph will be executed by AI agents working in parallel, coordinated through MCP Agent Mail with file reservations to prevent conflicts.

<quality_expectations>
Create a thorough, production-ready task graph. Include all necessary setup, implementation, testing, and documentation tasks. Go beyond the basics - consider edge cases, error handling, security considerations, and integration points. Each task should be specific enough for an agent to execute independently without ambiguity.
</quality_expectations>

## Project Information

### Links to Relevant Documentation

The behavioral specification and the upstream `sim-spec` contract (read before planning). Paths are
absolute — use them as-is:

- `/Users/punk1290/docs/simulation/00-overview.md` — system overview, glossary, document map
- `/Users/punk1290/docs/simulation/01-core-model.md` — diagram/resource/node/connection object model, integer-only resources, invariants
- `/Users/punk1290/docs/simulation/02-simulation-engine.md` — **the core to implement**: step-index convention (step 0 = initial state, step 1 = first executed step), the two-phase (snapshot/commit) synchronous step model — whose M1-relevant pipeline is snapshot → eligibility → flow resolve+stage → commit → record → step-limit check (the doc's register/trigger/modifier phases are out of M1 scope) — contention/ordering, and the determinism rules + seeded-PRNG draw order
- `/Users/punk1290/docs/simulation/03-nodes.md` — Pool and Source behavior and defaults (Source defaults to `automatic` and is push-out-only; Pool holds integer resources, starts at 0)
- `/Users/punk1290/docs/simulation/04-connections.md` — resource connection semantics; default flow rate = 1
- `/Users/punk1290/docs/simulation/06-activation-and-flow.md` — activation modes (automatic fires every step) and push/pull × any/all flow modes (only what tap & bucket needs for M1)
- `/Users/punk1290/docs/simulation/08-charts-and-output.md` — the `RunResult` contract and series shape (`series[nodeId][step]`); only `showInChart` nodes are recorded
- `/Users/punk1290/docs/simulation/05-labels-and-expressions.md` — label grammar (context only; `sim-expression` owns parsing — the engine just calls it; only the plain integer flow-rate form is exercised in M1)
- `/Users/punk1290/docs/simulation/11-implementation-roadmap.md` — Phase 1 scope and the tap & bucket reference fixture/acceptance test
- `/Users/punk1290/docs/simulation/repos/index.html` — repository catalog; see the `sim-engine` entry (note the runner-location deviation described in the project background)
- The **`sim-spec` repository** (built first, at `/Users/punk1290/git/opensim/sim-spec`): its diagram **JSON Schema** (`schema/diagram.schema.json`), the **tap & bucket fixture** (`fixtures/tap-and-bucket.json` — input diagram + `run` params + expected series), the **conformance runner** (the Rust crate `sim-conform` at `crates/sim-conform/`), and the **engine-adapter contract** this milestone must implement against (normative in `docs/contract-m1.md`). Read these to match field names and the adapter's exact JSON in/out shape. `sim-spec` is **not** a Rust crate to link — it is schema + fixtures + a runner; consume the schema/fixtures as data and drive the `sim-conform` binary against this engine's adapter.
- The **`sim-expression` repository** (built second, at `/Users/punk1290/git/opensim/sim-expression`): its **public evaluation API** (`evaluate_flow_rate(label: &str, env: &impl Environment, rng: &mut impl Rng) -> Result<i64, LabelError>` with the `Environment` and `Rng` traits) — wire flow-rate evaluation through it rather than reimplementing label parsing. Package `sim-expression` v0.1.0; add it as a Cargo path dependency `{ path = "../sim-expression" }` (no workspace exists at the `opensim` root).

### Project Description

Bootstrap Milestone 1 of the `sim-engine` repository: the deterministic, headless simulation core for
a node-based resource-economy platform. Implement the engine core and the smallest node set needed to
make the `sim-spec` "tap & bucket" golden fixture pass — the discrete time-step loop and the
two-phase synchronous step model, a `pool` node, an automatic `source` node, and an integer-rate
`resource` connection — producing a per-step `RunResult` series. Provide a JSON-in/JSON-out
conformance adapter that the `sim-spec` conformance runner drives, and wire CI to run the `sim-spec`
fixtures so the build is gated on conformance. Depend on `sim-expression` (built in the prior
milestone) and call its public evaluation API to resolve each connection's flow rate — do not write
your own label parser. Do not implement any other node type, randomness behavior, or a WASM build;
keep the surface minimal and grow it in lockstep with `sim-spec` and `sim-expression` later.

### Technical Stack

- **Language:** Rust (the pinned foundation compute language; it shares a runtime/ABI with
  `sim-expression`, which it links directly). Cargo workspace.
- **Depends on `sim-spec`** for: the diagram JSON Schema (validate inputs against it), the golden
  fixtures, the conformance runner, and the engine-adapter contract — consumed via a path/git
  dependency or vendored copy. CI invokes `sim-spec`'s `conform` over the fixtures.
- **Depends on `sim-expression`** for label evaluation: call its public API
  (`evaluate_flow_rate(label, env, rng) -> Result<i64, LabelError>`) to resolve each connection's flow
  rate. The engine provides the `Environment`/`Rng` implementations `sim-expression` expects. Do not
  reimplement label parsing.
- **Deliverable shape:** a native Rust **library** crate (the engine) plus a small **adapter binary**
  implementing `sim-spec`'s JSON-in/JSON-out conformance contract. No WASM build in M1 (it is a later
  concern; note only that when it lands, native and WASM must build from one codebase and bit-match).
- **Engine internals:** the step loop + two-phase synchronous step model from `02`; a seeded PRNG
  abstraction wired in (and passed to `sim-expression`) but unexercised by M1's no-randomness fixture;
  a `RunResult` type matching `08`.
- **CI:** build + unit tests + the `sim-spec` conformance run, on every push. No network, no database,
  no service dependencies.

### Specific Requirements

> The task-graph template you are filling contains generic "production-ready / go beyond the basics /
> consider security, performance, integrations" guidance and a broad completeness checklist.
> **Override all of it.** This is a deliberately minimal foundation milestone. Do **not** add
> security, performance, deployment, WASM, or extra-feature tasks beyond the deliverables below.
> "Complete" here means exactly: the engine core, the three element types the fixture needs, the
> conformance adapter, and their tests/CI/docs — nothing more. If any proposed task would add a node
> type, randomness, a label parser, or engine behavior the tap & bucket fixture does not exercise,
> drop it; it belongs to a later milestone.

- **Exactly these deliverables, nothing else:** (1) the engine **core** — the discrete time loop and
  the two-phase (snapshot/commit) synchronous step model per `02` (register/trigger/modifier phases
  are out of M1 scope); (2) the node set the fixture needs — a `pool` and an
  automatic `source`; (3) an integer-rate `resource` connection whose label is resolved by calling
  **`sim-expression`**; (4) the **conformance adapter** implementing `sim-spec`'s JSON-in/JSON-out
  contract; plus tests, CI wiring, and the docs named below.
- **Depend on `sim-expression` for label evaluation.** Call its public API to resolve flow rates and
  supply the `Environment`/`Rng` it needs; do not write a label parser in this repo.
- **Match `sim-spec` exactly.** Validate input diagrams against `sim-spec`'s JSON Schema; read the
  fixture and produce the `RunResult` shape from `08` verbatim. The adapter's JSON in/out must match
  `sim-spec`'s engine-adapter contract field-for-field.
- **Step-index convention is normative.** Step 0 = initial state (no firing); step 1 = first executed
  step. `run.steps = N` executed steps ⇒ each recorded series has **N+1** entries (indices 0..N).
- **Tap & bucket behavioral target:** an automatic `source` (flow rate `1`, push-out) feeding a
  `pool` that starts at `0`; the pool has `showInChart: true` so it is recorded; the pool series is
  `[0, 1, 2, …, N]`. Ground the firing/push mechanics in `03` (source is push-out-only) and `06`
  (flow modes) — do not invent a transfer rule. The run terminates at the step limit (M1 has **no**
  End Condition node).
- **Determinism.** A run with a fixed seed is exactly reproducible; the conformance diff is exact (no
  tolerance). M1 has no randomness, so output is seed-independent — state that, and still scaffold the
  seeded PRNG and per-run state reset so later milestones inherit them. Resource counts and flow rates
  are non-negative integers (M1 math is integer-only, hence trivially deterministic).
- **Conformance is the gate.** `conform tap-and-bucket --engine <this engine's adapter>` must exit 0.
  Wire CI to run `sim-spec`'s conformance over the fixtures on every push; a red conformance run
  blocks merge.
- **Growth discipline.** Add a short CONTRIBUTING/architecture note: node types grow one at a time,
  in lockstep with `sim-spec`, and label forms grow in lockstep with `sim-expression`; do not pre-build
  node types the schema cannot yet express or label forms the evaluator does not yet support. Record
  which `sim-expression` API version M1 depends on.
- **Task-graph shape.** Keep tasks small and independently executable, with a clear acyclic
  dependency chain: scaffold → engine core → nodes + connection (calling `sim-expression`) →
  conformance adapter → CI + docs. Each task should be completable without coordinating file edits
  with another in-flight task.

---

## Your Task

Analyze this project and create a comprehensive **Beads task graph** using the `bd` CLI. Beads provides dependency-aware, conflict-free task management for multi-agent execution.

---

<critical_constraint>
Your ONLY output is a bash shell script containing `bd create` and `bd dep add` commands. Do NOT use `bd add` — the correct command to create a bead is `bd create`. Use `bd dep add` for dependencies between task beads. Do not implement anything yourself.

The script MUST create a single parent **epic** first (`bd create -t epic`) and parent **every** task bead to it via `--parent "$EPIC"`, so the whole project is one trackable rollup. The epic is an organizational rollup only — never make it a blocking dependency (do NOT `bd dep add` to or from the epic; `bd dep add` is for real ordering edges between task beads, and a blocking edge on an epic both excludes it wrongly and inverts `bd dep tree`). Membership is the `--parent` relationship, nothing else.
</critical_constraint>

## Output Format

Generate a shell script that creates the full task graph. The script should:

1. **Initialize Beads** (if not already initialized)
2. **Create one parent epic** (`bd create -t epic`) representing the whole project, capturing its ID into `$EPIC`
3. **Create all task beads** with appropriate priorities, each parented to the epic via `--parent "$EPIC"`
4. **Establish dependencies** between task beads (ordering edges only — never to or from the epic)

### Example Output

```bash
#!/bin/bash
# Project: sim-engine
# Generated: 2026-06-26

set -e

# Initialize beads if needed
if [ ! -d ".beads" ]; then
    bd init
fi

echo "Creating project beads..."

# ========================================
# Parent epic — every task below is parented to it (--parent "$EPIC").
# The epic is an organizational rollup: it is NEVER given a blocking dep
# (no `bd dep add` to or from it) and is never dispatched as work itself.
# ========================================

EPIC=$(bd create "Epic: sim-engine" -t epic -p 0 --silent)
bd update "$EPIC" --status in_progress   # rollup, not dispatchable work — keep it out of `bd ready`

# ========================================
# Phase 1: Project Setup & Infrastructure
# ========================================

SETUP_VITE=$(bd create "Initialize project with Vite + React + TypeScript" -p 0 --parent "$EPIC" --silent)

SETUP_LINT=$(bd create "Configure ESLint, Prettier, and TypeScript strict mode" -p 1 --parent "$EPIC" --silent)
bd dep add $SETUP_LINT $SETUP_VITE

SETUP_TAILWIND=$(bd create "Set up Tailwind CSS with design system tokens" -p 1 --parent "$EPIC" --silent)
bd dep add $SETUP_TAILWIND $SETUP_VITE

SETUP_TESTING=$(bd create "Configure testing framework (Vitest + Testing Library)" -p 1 --parent "$EPIC" --silent)
bd dep add $SETUP_TESTING $SETUP_LINT

# ========================================
# Phase 2: Core Architecture
# ========================================

API_CLIENT=$(bd create "Implement API client with error handling and retries" -p 0 --parent "$EPIC" --silent)
bd dep add $API_CLIENT $SETUP_VITE

STATE_MGMT=$(bd create "Set up global state management (Zustand/Jotai)" -p 0 --parent "$EPIC" --silent)
bd dep add $STATE_MGMT $SETUP_VITE

AUTH_CONTEXT=$(bd create "Create authentication context and hooks" -p 0 --parent "$EPIC" --silent)
bd dep add $AUTH_CONTEXT $STATE_MGMT
bd dep add $AUTH_CONTEXT $API_CLIENT

# ... continue for all phases ...

echo ""
echo "Bead graph created! View with:"
echo "  bd show $EPIC          # The parent epic and its rollup"
echo "  bd children $EPIC      # All task beads under the epic"
echo "  bd ready              # List unblocked tasks (the epic itself is not work)"
```

---

## Bead Creation Guidelines

### Epic / Hierarchy (REQUIRED)
- Create exactly **one parent epic** for the whole project: `EPIC=$(bd create "Epic: <project summary>" -t epic -p 0 --silent)`.
- Parent **every** task bead to it: add `--parent "$EPIC"` to every `bd create`.
- The epic is a **rollup, not work**: never `bd dep add` to or from it. Membership is `--parent`; `bd dep add` is reserved for real ordering edges *between task beads*. A blocking edge on an epic wrongly keeps it out of (or drops it into) `bd ready` and inverts `bd dep tree`.
- **Keep the epic out of `bd ready`** by marking it active right after creation: `bd update "$EPIC" --status in_progress`. `bd ready` excludes `in_progress`/`blocked`/`deferred`/`hooked`. Do **not** rely on `--exclude-type epic` — that flag is ineffective on some `bd`/`bn` builds, whereas status-based exclusion works everywhere.
- For very large projects you MAY use phase sub-epics (each `--parent "$EPIC"`, each with its own children), but a single top-level epic is the default and is sufficient for most projects.

### Priority Levels
- `-p 0` = Critical (blocking other work)
- `-p 1` = High (important but not blocking)
- `-p 2` = Medium (standard work)
- `-p 3` = Low (nice to have)

### Dependency Rules
1. Never create cycles
2. Every bead should have a clear dependency chain back to setup tasks
3. Use `bd dep add CHILD PARENT` (child depends on parent completing first)
4. Parallel work should share a common ancestor, not depend on each other
5. `bd dep add` is for ordering edges **between task beads only** — never use it to attach a task to the epic (that is `--parent`), and never add a blocking edge to or from the epic

### Task Granularity
- Each bead should be completable in **under 750 lines of code**
- Tasks should be atomic enough for one agent to complete without coordination
- If a task requires multiple file areas, consider splitting by file area

---

## File Reservation Planning

For each major work area, note the file patterns that will need exclusive reservation:

```bash
# Example reservation notes (add as bead descriptions)
# Auth work: src/auth/**, tests/auth/**, src/hooks/useAuth*
# API client: src/api/**, src/lib/fetch*, tests/api/**
# UI components: src/components/{ComponentName}/**, tests/components/{ComponentName}/**
```

This helps agents claim appropriate file surfaces when they start work.

---

## Context Documentation

Place any important context in `prompts/docs/` for agents to reference. This includes:
- Architecture decisions
- API documentation
- Design system specs
- External service integration guides

---

## Verification Steps

After generating the script:

1. **Run it**: `chmod +x setup-beads.sh && ./setup-beads.sh`
2. **Check the rollup**: `bd children "$EPIC"` should list every task bead, and `bd dep tree` should show them under the epic with no orphan (un-parented) tasks
3. **Check ready work**: `bd ready` should show initial setup tasks and **not** the epic. Epics are rollups, never dispatched as work — mark the epic `in_progress` right after creating it so status-based exclusion keeps it out of `bd ready` on every build.

---

## Completeness Checklist

Ensure your task graph includes:

- [ ] A single parent epic (`-t epic`); every task bead parented to it via `--parent "$EPIC"`, with no orphan tasks and no blocking dep to/from the epic
- [ ] All setup and configuration tasks
- [ ] Core architecture and shared utilities
- [ ] Feature implementation tasks (broken into small units)
- [ ] Error handling and edge cases
- [ ] Unit and integration tests for each feature
- [ ] API documentation
- [ ] Security considerations (input validation, auth checks)
- [ ] Performance considerations where relevant
- [ ] CI/CD and deployment tasks
- [ ] Clear dependency chains with no cycles
