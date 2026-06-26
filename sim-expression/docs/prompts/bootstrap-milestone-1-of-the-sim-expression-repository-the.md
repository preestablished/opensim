# Project Planning with Beads

## Agent Instructions

You are an expert software architect creating a comprehensive task breakdown. This task graph will be executed by AI agents working in parallel, coordinated through MCP Agent Mail with file reservations to prevent conflicts.

<quality_expectations>
Create a thorough, production-ready task graph. Include all necessary setup, implementation, testing, and documentation tasks. Go beyond the basics - consider edge cases, error handling, security considerations, and integration points. Each task should be specific enough for an agent to execute independently without ambiguity.
</quality_expectations>

## Project Information

### Links to Relevant Documentation

The behavioral specification and the upstream `sim-spec` contract (read before planning). Paths are absolute — use them as-is:

- `/Users/punk1290/docs/simulation/00-overview.md` — system overview, glossary, document map
- `/Users/punk1290/docs/simulation/05-labels-and-expressions.md` — **the grammar this repo implements**: the full label/formula grammar and the function library. For M1, implement only the "fixed rate" form; this doc defines the roadmap for later forms.
- `/Users/punk1290/docs/simulation/04-connections.md` — where flow-rate labels are used; the absent-label default rate = 1
- `/Users/punk1290/docs/simulation/02-simulation-engine.md` — determinism rules and the fixed seeded-PRNG draw order (for the RNG interface you scaffold now and exercise in later, randomness-bearing milestones)
- `/Users/punk1290/docs/simulation/01-core-model.md` — integer-only resources/rates; the value model
- `/Users/punk1290/docs/simulation/11-implementation-roadmap.md` — Phase 0 lists the label/expression parser as foundation work
- `/Users/punk1290/docs/simulation/repos/index.html` — repository catalog; see the `sim-expression` entry (Rust + WASM; must share a runtime/ABI with `sim-engine`, which links it)
- The **`sim-spec` repository** (built first, e.g. at `~/git/sim-spec`): its version and the label grammar as encoded there. **If this repo is not yet on disk, do not block** — `sim-spec` M1 has no label fixtures and exposes no shared Rust types this milestone must import, so the M1 coupling is light: plan against the grammar in `05-labels-and-expressions.md` above, align label syntax to it, and verify via this crate's own tests. Treat the repo as a future reference, not a required read.

### Project Description

Bootstrap Milestone 1 of the `sim-expression` repository: the label and expression engine for a node-based resource-economy platform. Establish the evaluator architecture — a tokenizer, an AST, and an evaluator with an injected environment (node values, diagram default die) and an injected seedable RNG, plus a clear error/validation model — and a stable, documented public evaluation API that the simulation engine will call to turn a connection's label into a flow rate. Implement exactly one fully-deterministic label form: a fixed non-negative integer flow rate (`0`, `2`, `13`), with an absent or empty label evaluating to the default `1`. Defer all other grammar (dice, intervals, multipliers, percentages, conditions and ranges, modifiers, triggers, the math function library, and register formulas) and any WASM build to later milestones, each added one form at a time in lockstep with what the engine needs. Do not depend on `sim-engine`. Verify with the crate's own unit tests over label-string → expected-value cases, including rejection of malformed input.

### Technical Stack

- **Language:** Rust (the pinned foundation compute language). The crate **must share a runtime/ABI with `sim-engine`** (which will link it directly in milestone #3), so keep it a plain Rust library with no exotic dependencies. Cargo crate/workspace.
- **Deliverable shape:** a native Rust **library** exposing the public evaluation API. The crate should be structured to compile to **WASM** later (per the catalog), but a working WASM build is **not** part of M1.
- **Architecture:** tokenizer → AST → evaluator, designed so new grammar forms are additive (new AST node kinds + evaluator arms) without changing the public API shape.
- **Injected interfaces:** an `Environment` trait (look up node values, the diagram default die) and a seedable `Rng` trait — both injected, never global. M1's single form (integer literal) uses neither at runtime, but they are part of the API surface the engine depends on, so define them now.
- **Error model:** a typed `LabelError` (parse error, unsupported form, out-of-range) returned from evaluation; no panics on malformed input.
- **Testing/CI:** unit tests over label-string → expected-value cases (valid and malformed); CI runs build + tests on every push. No network, no database, no service dependencies.

### Specific Requirements

> The task-graph template you are filling contains generic "production-ready / go beyond the basics / consider security, performance, integrations" guidance and a broad completeness checklist. **Override all of it.** This is a deliberately minimal foundation milestone. Do **not** add security, performance, WASM, or extra-feature tasks beyond the deliverables below. "Complete" here means exactly: the evaluator architecture, the public API + injected interfaces + error model, the single fixed-integer flow-rate form, and their tests/CI/docs — nothing more. If any proposed task would add another grammar form, the function library, register formulas, a WASM build, or a `sim-engine` dependency, drop it; it belongs to a later milestone.

- **Exactly these deliverables, nothing else:** (1) the **tokenizer → AST → evaluator** pipeline, built to be extended; (2) the **public evaluation API** plus the injected `Environment` and `Rng` traits and the typed `LabelError`; (3) exactly **one** label form — a fixed non-negative integer flow rate, with absent/empty label ⇒ `1`; plus tests, CI, and the docs named below.
- **Freeze and document the public API.** This API is the contract `sim-engine` (#3) links against — the function `evaluate_flow_rate(label: &str, env: &impl Environment, rng: &mut impl Rng) -> Result<i64, LabelError>`, with the `Environment`/`Rng` traits and `LabelError` as part of the surface. The `sim-engine` M1 prompt is written against exactly these names, so **keep `evaluate_flow_rate` / `Environment` / `Rng` / `LabelError` as the public surface.** You may refine internal details, but if you rename any of these you must also update the `sim-engine` prompt.
- **M1 value type is integer.** The fixed-rate form evaluates to a non-negative integer (`i64`). Note that the value model will broaden in later forms (percentages, fractional modifiers); design the AST/evaluator so that is an additive change, but **do not** implement non-integer results now.
- **Minimal grammar, enforced — and no speculative scaffolding.** Support only the fixed non-negative integer literal and the absent/empty-label default of `1`. Explicitly reject (with a clear `LabelError`) anything else for now — dice, intervals, multipliers, percentages, conditions, modifiers, triggers, function calls — rather than half-parsing them. **Do not pre-author AST node kinds, tokens, or evaluator arms for the deferred forms.** "Extensible" means the architecture *admits* later additions cleanly, not that placeholders for them ship now — only the integer-literal path exists in M1. Record the deferred forms in a doc.
- **Determinism.** Evaluation is pure and deterministic. M1's single form uses no randomness, so results are seed-independent — state that, and still define the seedable `Rng` interface (and note the fixed draw-order rule from `02`) so randomness-bearing forms slot in later without API change.
- **Validation/error tests.** Include negative cases: non-numeric labels, negative numbers, trailing garbage, empty vs. whitespace — each must error cleanly (no panic) or resolve to the documented default, per spec.
- **Do NOT depend on `sim-engine`.** This crate is upstream of the engine.
- **Growth discipline.** Add a short CONTRIBUTING/architecture note: grammar grows one form at a time, in lockstep with what `sim-engine` needs, and the public API stays stable across additions. List the deferred grammar forms and the (future) shared label-conformance fixture idea.
- **Task-graph shape.** Keep tasks small and independently executable, with a clear acyclic dependency chain: scaffold → tokenizer/AST → evaluator + public API/traits/error model → fixed-rate form + tests → CI + docs. Each task should be completable without coordinating file edits with another in-flight task.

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
# Project: sim-expression
# Generated: 2026-06-26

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
