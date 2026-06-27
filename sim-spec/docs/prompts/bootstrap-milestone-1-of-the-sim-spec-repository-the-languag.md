# Project Planning with Beads

## Agent Instructions

You are an expert software architect creating a comprehensive task breakdown. This task graph will be executed by AI agents working in parallel, coordinated through MCP Agent Mail with file reservations to prevent conflicts.

<quality_expectations>
Create a thorough, production-ready task graph. Include all necessary setup, implementation, testing, and documentation tasks. Go beyond the basics - consider edge cases, error handling, security considerations, and integration points. Each task should be specific enough for an agent to execute independently without ambiguity.
</quality_expectations>

## Project Information

### Links to Relevant Documentation

The behavioral specification and architecture docs (read before planning). Paths are absolute — use
them as-is; do not rely on `~` expansion in the Read tool:

- `/Users/punk1290/docs/simulation/00-overview.md` — system overview, glossary, document map
- `/Users/punk1290/docs/simulation/01-core-model.md` — diagram/resource/node/connection object model, integer-only resources, invariants
- `/Users/punk1290/docs/simulation/02-simulation-engine.md` — **step-index convention (step 0 = initial state, step 1 = first executed step)**, the two-phase synchronous step model, determinism rules
- `/Users/punk1290/docs/simulation/03-nodes.md` — Pool and Source behavior and defaults (Source defaults to `automatic`)
- `/Users/punk1290/docs/simulation/04-connections.md` — resource connection semantics, default flow rate = 1
- `/Users/punk1290/docs/simulation/05-labels-and-expressions.md` — label grammar (only the plain integer rate matters for M1)
- `/Users/punk1290/docs/simulation/08-charts-and-output.md` — the `RunResult` series contract (shape of the expected per-step output a fixture asserts against; note only `showInChart` nodes are recorded)
- `/Users/punk1290/docs/simulation/10-data-model-and-persistence.md` — **the diagram JSON schema this milestone formalizes** (fields, validation rules, versioning)
- `/Users/punk1290/docs/simulation/11-implementation-roadmap.md` — Phase 0/1 scope and the reference fixtures, including "tap & bucket"
- `/Users/punk1290/docs/simulation/repos/index.html` — repository catalog; see the `sim-spec` entry for repo responsibilities (but note the **Deliberate deviation** above re: the runner)
- `/Users/punk1290/docs/simulation/services/index.html` — service catalog (context only; no services are built in this milestone)

### Project Description

Bootstrap Milestone 1 of the `sim-spec` repository: the language-neutral contract for a node-based
resource-economy simulation platform. Deliver three things and nothing more — (a) a **minimal diagram
JSON Schema** covering only a `pool` node, a `source` node, and a `resource` connection with an
integer flow-rate label; (b) the **"tap & bucket" golden fixture**: a single `source → pool` diagram
plus its expected per-step resource series; and (c) a **conformance runner** that validates a fixture
diagram against the schema, defines the fixture file format (input diagram + run parameters + expected
per-step series), and provides a pluggable engine-adapter interface so a future engine can be checked
against the expected output (with a stub/self-check mode that runs today, before any engine exists).
This is the foundation repo that everything else is tested against; keep the surface minimal and grow
it one node type at a time in later milestones.

### Technical Stack

- **Diagram schema:** JSON Schema (draft 2020-12), as data. Language-neutral — it is the contract, not code. The resource connection's **flow-rate label is a JSON string** constrained by the schema to non-negative-integer syntax (pattern `^(0|[1-9][0-9]*)$`), matching the canonical raw-text `label` field in `04`/`05`/`10` — **not** a raw JSON number. This deliberately reserves the seam where `sim-expression` later widens the grammar to full expressions; moving from number→string afterward would be a breaking schema/changelog event, so it is pinned now.
- **Fixtures:** JSON files, each containing `{ name, description, diagram, run: { mode, seed, steps }, expect: { series: { <nodeId>: number[] } } }`. `run.mode` is the execution mode from `02` — for M1 the only value needed is `"quick"` (headless single deterministic play). `run.steps` = N executed steps; with the step-0 baseline recorded, each series therefore has **N+1** entries (indices 0..N). Series are per-step integer arrays following the step-0-baseline convention from `02`/`08`. **`expect.series` keys exactly the diagram's `showInChart` nodes** — no more, no less (for tap & bucket: only the pool; the `source` has no series). This same key-set is what a conforming adapter must emit, and `conform` diffs the two key-sets strictly.
- **Conformance runner:** a small **Rust** CLI crate (matches the pinned foundation language so the Rust `sim-engine` can consume it directly as a dev-dependency / invoke it in CI). It must expose at least:
  - `validate <fixture-or-diagram>` — validate against the JSON Schema **and** run the fixture self-consistency checks (enumerated under *Specific Requirements*); non-zero exit on violation. This is the "no engine wired" mode: it performs **no** behavioral simulation and does **not** diff `expect` — it only proves the fixture/diagram is well-formed and internally consistent.
  - `conform <fixtures...> --engine <adapter>` — run each fixture's `diagram`+`run` through an engine **adapter** and diff the adapter's actual series against `expect.series`; non-zero exit on mismatch. The diff is **exact** (no tolerance) and **key-set-strict**: the adapter's output series key-set must equal `expect.series`'s key-set — any extra or missing nodeId, or any differing value/length, is a conformance failure.
  - **Engine-adapter JSON contract (normative — freeze this now; downstream repos depend on it).** The boundary is JSON-in/JSON-out over a subprocess CLI (so an engine in **any** language can be tested), with an in-process Rust trait mirroring the same shapes:
    - **Input (adapter stdin):** `{ "diagram": <the fixture's diagram object>, "run": { "mode": "quick", "seed": <int>, "steps": <int> } }` — exactly the fixture's `diagram` and `run` blocks, passed verbatim. The adapter **never** receives `expect`.
    - **Output (adapter stdout):** `{ "series": { "<nodeId>": number[] } }` — the **same shape** as `expect.series`, keyed by exactly the diagram's `showInChart` nodes, each array carrying the **N+1** step-0-baseline entries (indices `0..run.steps`).
  - A built-in **reference adapter** so `conform` is runnable today (before `sim-engine` exists). It **independently computes** the series from the `diagram` by applying the normative M1 step semantic (see *Specific Requirements*) — it must **never** read or echo `expect`, so a green `conform` is a real check, not a tautology. The reference adapter and the `validate`/"no engine wired" mode are **distinct**: the former simulates and diffs, the latter only validates well-formedness.
- **Tooling:** Cargo workspace; CI (GitHub Actions or equivalent) that runs `validate` over all fixtures and `conform` with the reference adapter on every push; standard repo hygiene (README, license, `.gitignore`).
- **No** web/runtime/service dependencies, no database, no network. This repo is schema + data + a thin runner.

### Specific Requirements

> The task-graph template you are filling contains generic "production-ready / go beyond the basics /
> consider security, performance, integrations" guidance and a broad completeness checklist.
> **Override all of it.** This is a deliberately minimal foundation milestone. Do **not** add
> security, performance, API-documentation, deployment, or extra-feature tasks beyond the three
> deliverables below. "Complete" here means exactly the three deliverables and their tests/CI/docs —
> nothing more. If any proposed task would pull in a second node type, a second label form, or engine
> behavior beyond what the tap & bucket fixture needs, drop it; it belongs to a later milestone.

- **Exactly three deliverables, nothing else:** (1) the minimal diagram JSON Schema; (2) the tap &
  bucket golden fixture + the fixture file format; (3) the thin conformance runner + its
  engine-adapter contract. Plus their tests, CI wiring, and the docs named below.
- **Minimal surface, enforced — with the exact fields named** (the schema task owns these; downstream
  repos cross-reference them, so pin the names from `10` rather than leaving them implicit):
  - **Node** carries `id`, `type` (`"pool"` | `"source"` only in M1), `label` (display name),
    `activationMode` (M1 needs `"automatic"`; this is how a node is marked automatic), and
    `showInChart` (boolean — **this is a schema-owned field**, the chart-recording flag from `08`).
    `showInChart: true` is **permitted only on `pool` nodes** in M1; a `source` carries no value series,
    so the schema (or a validate rule) must reject `showInChart: true` on a `source`.
  - **Pool** also carries `resources` — its initial held count, represented as an **object keyed by
    the implicit default color id** (e.g. `{ "default": 0 }`), matching the per-color shape in `10` so
    later color milestones add keys instead of changing the field's type. A pool's value (the charted
    series) is the sum of its `resources` counts (= the default-color count in M1).
  - **Resource connection** carries `id`, `kind` (`"resource"`), `originId`, `targetId`, and the
    flow-rate `label` (the integer-syntax string above). **Endpoint types are constrained in M1:**
    `originId` must reference a `source` and `targetId` must reference a `pool`. (This tightens the
    surface; it does not add node types.)
  - No drains/gates/converters/registers/delays/queues, no dice/intervals/percentages/`all`, no state
    connections, no user colors beyond the implicit default, no capacity logic beyond what `pool`
    minimally needs. Do not pre-author schema for unbuilt node types.
- **Integer-only resources.** Resource counts and flow rates are non-negative integers; the schema
  must reject fractional values.
- **Step-index convention is normative.** Step 0 = initial state (no firing); step 1 = first executed
  step. The fixture's expected series must follow this exactly. Pin it in the fixture and in a doc note.
- **"Tap & bucket" expected behavior:** a `source` (flow rate `1`, `automatic`) feeding a `pool`
  that starts at `0`. The pool node **must set `showInChart: true`** so its value is recorded in
  `RunResult.series` (per `08`). For `run.steps = N` executed steps, the pool series has **N+1**
  entries `[0, 1, 2, …, N]` (the step-0 baseline plus one value per executed step). **Pin the canonical
  fixture concretely:** `run.steps = 5`, `run.seed = 0`, `run.mode = "quick"`, and the pool's expected
  series is **exactly `[0, 1, 2, 3, 4, 5]`** (6 entries). This is *the* golden reference, so its exact
  N and array are normative — do not leave N to the implementer. Align it with the `RunResult` series
  shape in `08`.
- **Normative M1 step semantic (write it down — don't leave it implied by the one example).** The
  tap & bucket array is an *instance* of a rule the reference adapter (and later `sim-engine`) must
  implement; state the rule explicitly: step 0 records initial held resources (the pool's initial
  count, 0). For each executed step `t ≥ 1`, every node whose `activationMode` is `automatic` fires;
  a firing `source` emits its outgoing resource connection's integer flow-rate `r` units into the
  target; a `pool`'s value at step `t` equals its value at `t−1` plus net inbound this step, with no
  capacity limit in M1. `automatic` is encoded as the node's `activationMode` field (Source defaults
  to `automatic` per `03`). This is the minimal slice of the `02` two-phase step model that M1
  exercises — name it so an adapter author can implement it from the doc, not by curve-fitting `[0,1,…,N]`.
- **Determinism.** A run with a fixed seed is exactly reproducible; the conformance diff is exact
  (no tolerance). Fixed-label diagrams are seed-independent; dice-label diagrams consume `run.seed`
  through the normative PRNG and draw-order contract.
- **Schema validation must reject malformed diagrams.** Include negative/round-trip tests: unknown
  node `type`, dangling `originId`/`targetId`, fractional initial resources, missing required fields.
- **Enumerate the fixture self-consistency rules `validate` enforces** (so the validate-vs-conform
  split is crisply testable, and `validate` has measurable success criteria beyond bare JSON-Schema
  conformance). At minimum: (1) every key in `expect.series` references a node that exists in
  `diagram.nodes` **and** has `showInChart: true`; (2) each series array length equals `run.steps + 1`;
  (3) `run.mode == "quick"`; (4) every series value is a non-negative integer; (5) `series[i][0]`
  equals that node's initial held-resource count (the step-0 baseline). These are *fixture* checks
  (run by `validate`), separate from the *behavioral* diff (run by `conform`).
- **Conformance runner is the contract surface.** Keep it thin. Define the fixture file format and
  the JSON-in/JSON-out engine-adapter interface clearly enough that the future `sim-engine` repo's
  first milestone is literally "implement an adapter that makes the tap & bucket fixture pass." Ship
  a built-in reference/stub adapter so `conform` runs today, before any engine exists. (See the
  "Deliberate deviation from the repo catalog" note in the project background — also add a task to
  reconcile `repos/index.html` with this decision.)
- **CI gate.** `validate` + `conform` (reference adapter) must run green in CI; a red conformance run
  blocks merge. Future schema/behavior changes require a deliberate fixture update + a changelog
  entry (sim-spec owns a schema/behavior changelog).
- **Growth discipline.** Add a short CONTRIBUTING/architecture note: schema and fixtures grow one
  node type at a time, in lockstep with the engine implementing them, so the conformance suite is
  always green and always meaningful.
- **Task-graph shape.** Keep tasks small and independently executable, with a clear acyclic
  dependency chain: **scaffold → contract note → schema → (fixtures + runner/adapter) → CI + docs.**
  The **contract note** is an early foundation task (right after scaffold, before schema): it writes
  down the **step-index convention, the normative M1 step semantic, the field-name table** (`type`,
  `activationMode`, `resources`, `showInChart`, connection `label`/`originId`/`targetId`), and the
  **engine-adapter JSON contract**. These are *inputs* the schema, fixtures, and reference adapter are
  authored against — **not** a docs-phase output. (Do not bury the semantic/field contract in the final
  CI+docs phase; the reference adapter and fixtures depend on it.) Each task should be completable
  without coordinating file edits with another in-flight task.

---

## Your Task

Analyze this project and create a comprehensive **Beads task graph** using the `bd` CLI. Beads provides dependency-aware, conflict-free task management for multi-agent execution.

---

<critical_constraint>
Your ONLY output is a bash shell script. Do NOT use `bd add` — the correct command to create a bead is `bd create`. Use `bd dep add` for dependencies. Do not implement anything yourself.
</critical_constraint>

## Output Format

Generate a shell script that creates the full task graph. The script should:

1. **Initialize Beads** (if not already initialized)
2. **Create all beads** with appropriate priorities
3. **Establish dependencies** between beads

### Example Output

```bash
#!/bin/bash
# Project: sim-spec
# Generated: 2026-06-25

set -e

# Initialize beads if needed
if [ ! -d ".beads" ]; then
    bd init
fi

echo "Creating project beads..."

# ========================================
# Phase 1: Project Setup & Infrastructure
# ========================================

SETUP_VITE=$(bd create "Initialize project with Vite + React + TypeScript" -p 0 --silent)

SETUP_LINT=$(bd create "Configure ESLint, Prettier, and TypeScript strict mode" -p 1 --silent)
bd dep add $SETUP_LINT $SETUP_VITE

SETUP_TAILWIND=$(bd create "Set up Tailwind CSS with design system tokens" -p 1 --silent)
bd dep add $SETUP_TAILWIND $SETUP_VITE

SETUP_TESTING=$(bd create "Configure testing framework (Vitest + Testing Library)" -p 1 --silent)
bd dep add $SETUP_TESTING $SETUP_LINT

# ========================================
# Phase 2: Core Architecture
# ========================================

API_CLIENT=$(bd create "Implement API client with error handling and retries" -p 0 --silent)
bd dep add $API_CLIENT $SETUP_VITE

STATE_MGMT=$(bd create "Set up global state management (Zustand/Jotai)" -p 0 --silent)
bd dep add $STATE_MGMT $SETUP_VITE

AUTH_CONTEXT=$(bd create "Create authentication context and hooks" -p 0 --silent)
bd dep add $AUTH_CONTEXT $STATE_MGMT
bd dep add $AUTH_CONTEXT $API_CLIENT

# ... continue for all phases ...

echo ""
echo "Bead graph created! View with:"
echo "  bd ready              # List unblocked tasks"
```

---

## Bead Creation Guidelines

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
2. **Check ready work**: `bd ready` should show initial setup tasks

---

## Completeness Checklist

Ensure your task graph includes:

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
