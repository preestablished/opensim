# Schema test data

Sample diagrams exercised by the runner tests (`sim-spec-huu`). **Data only** —
no test code lives here.

- `valid/` — bare diagrams that **must pass** `sim-conform validate` (exit 0).
- `invalid/` — bare diagrams that **must be rejected** by `sim-conform validate`
  (non-zero exit). Each filename names the single defect it exercises.

Each file is one well-formed JSON diagram (not a fixture — no `run`/`expect`
wrapper), so `validate` applies the JSON Schema plus the referential endpoint
checks. The defects span both layers: pure schema rejections (unknown node type,
fractional/negative resources, flow-rate label as a JSON number or with a leading
zero, missing required fields, `showInChart:true` on a source, an extra resource
color, a wrong `version`) and referential rejections (dangling `originId`/
`targetId`, an `originId` that is not a source, a `targetId` that is not a pool).

When the schema or its rules change, update these cases alongside a
schema/behavior changelog entry (see `docs/contract-m1.md` scope guard).
