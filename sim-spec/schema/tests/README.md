# Schema test data

Sample diagrams exercised by the runner tests (`sim-spec-huu`). **Data only** —
no test code lives here.

- `valid/` — bare diagrams that **must pass** `sim-conform validate` (exit 0).
- `invalid/` — bare diagrams that **must be rejected** by `sim-conform validate`
  (non-zero exit). Each filename names the single defect it exercises.

Each file is one well-formed JSON diagram (not a fixture — no `run`/`expect`
wrapper), so `validate` applies the JSON Schema plus the referential endpoint
checks. The defects span both layers:

- **Pure schema rejections:** unknown node type; fractional or negative initial
  resources; a flow-rate label that is a JSON number, fractional (`"1.5"`),
  negative (`"-1"`), or has a leading zero (`"01"`); missing required fields;
  `showInChart:true` on a source; an extra resource color; a wrong `version`.
- **Referential rejections:** a dangling `originId`/`targetId`, an endpoint pair
  outside the supported source-to-pool and pool-to-drain pairs, endpoint-sensitive
  label errors such as source-to-pool `"all"`, and topology/cardinality errors.

When the schema or its rules change, update these cases alongside a
schema/behavior changelog entry (see `docs/contract-m1.md` scope guard).
