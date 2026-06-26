# Vendored schema

`diagram.schema.json` is a **vendored copy** of the canonical M1 diagram schema,
which lives at `../../sim-spec/schema/diagram.schema.json`. It is embedded into
the engine at compile time (`include_str!` in `src/validate.rs`) so this crate
stays standalone — it does not `include_str!` across `../sim-spec`.

## Lockstep obligation

This copy **must** be kept byte-identical to the sim-spec canonical schema.
When the sim-spec contract changes, update this file in the same change.

Verify they match:

```sh
diff sim-engine/schema/diagram.schema.json sim-spec/schema/diagram.schema.json
```

A monorepo CI check enforcing this is tracked separately (see the M1 CI bead);
until then the lockstep is honor-system, so re-run the `diff` above whenever the
sim-spec schema is touched.
