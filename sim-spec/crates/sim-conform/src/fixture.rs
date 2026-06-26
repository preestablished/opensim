//! Fixture and diagram serde model.
//!
//! Stub for Milestone 1 scaffold. Will hold the `serde` types that deserialize a
//! fixture JSON file — `{ name, description, diagram, run, expect }` with the
//! closed-object (`deny_unknown_fields`) rules from `docs/fixture-format.md` —
//! and the diagram object model from `docs/contract-m1.md` §3.
//!
//! Ownership: **sim-spec-25n authors this serde model** (it is the first
//! consumer — `validate` must deserialize fixtures). The adapter interface
//! (sim-spec-qpi), reference adapter (sim-spec-zkg), and conform (sim-spec-kkq)
//! then consume these types read-only. If those tasks are ever run in parallel,
//! gate them on sim-spec-25n so this file has a single writer.
