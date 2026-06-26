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
# (canonical first, then the vendored copy — same argument order as CI)
diff -u sim-spec/schema/diagram.schema.json sim-engine/schema/diagram.schema.json
```

The sim-engine CI workflow enforces this: a "Vendored schema is in lockstep with
sim-spec" step runs the `diff` above on every push/PR (and is also triggered by a
change to the canonical `sim-spec/schema/diagram.schema.json`), failing the build
on any drift.
