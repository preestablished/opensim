//! The label-evaluation environment.
//!
//! [`SnapshotEnv`] implements the frozen [`sim_expression::Environment`] trait
//! (`node_value`, `default_die`) over a start-of-step snapshot of node values.
//! It is the read-only view a label/expression evaluation reaches the
//! surrounding simulation state through.
//!
//! Fixed-integer and `"all"` labels do not read the environment. Bare dice
//! labels (`D`, `2D`) read the diagram-level default die through it, while later
//! expression forms can read node values from the same start-of-step snapshot.

use std::collections::BTreeMap;

use sim_expression::Environment;

/// An [`Environment`] backed by a borrowed snapshot of node values.
///
/// The snapshot maps a node id to its current (committed) integer value — the
/// start-of-step view the engine evaluates against, so every evaluation within a
/// step observes a consistent state. Holding a borrow keeps per-evaluation
/// construction allocation-free; the engine builds one of these around its
/// current snapshot.
#[derive(Debug, Clone, Copy)]
pub struct SnapshotEnv<'a> {
    /// Node id -> current integer value (the committed snapshot).
    values: &'a BTreeMap<String, u64>,
    /// Diagram-level default die faces for bare dice labels.
    default_die: Option<u32>,
}

impl<'a> SnapshotEnv<'a> {
    /// Wrap a borrowed node-value snapshot as an [`Environment`].
    pub fn new(values: &'a BTreeMap<String, u64>, default_die: Option<u32>) -> Self {
        SnapshotEnv {
            values,
            default_die,
        }
    }
}

impl Environment for SnapshotEnv<'_> {
    fn node_value(&self, id: &str) -> Option<f64> {
        // Integer node counts represent exactly in f64 up to 2^53; the trait
        // returns full precision (truncation happens only at the point of use,
        // in sim-expression's evaluate_flow_rate). Counts above 2^53 would lose
        // precision, but that is far outside any realistic M1 range, and this
        // path is unused in M1 anyway (current labels reference no node).
        self.values.get(id).map(|&v| v as f64)
    }

    fn default_die(&self) -> Option<u32> {
        self.default_die
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snapshot() -> BTreeMap<String, u64> {
        let mut m = BTreeMap::new();
        m.insert("pool".to_string(), 3);
        m.insert("other".to_string(), 0);
        m
    }

    #[test]
    fn node_value_returns_known_value_as_f64() {
        let s = snapshot();
        let env = SnapshotEnv::new(&s, None);
        assert_eq!(env.node_value("pool"), Some(3.0));
        assert_eq!(env.node_value("other"), Some(0.0));
    }

    #[test]
    fn node_value_is_none_for_unknown_id() {
        let s = snapshot();
        let env = SnapshotEnv::new(&s, None);
        assert_eq!(env.node_value("ghost"), None);
    }

    #[test]
    fn default_die_returns_configured_value() {
        let s = snapshot();
        let env = SnapshotEnv::new(&s, Some(6));
        assert_eq!(env.default_die(), Some(6));
    }

    #[test]
    fn usable_through_the_environment_trait_object() {
        let s = snapshot();
        let env = SnapshotEnv::new(&s, None);
        let dynenv: &dyn Environment = &env;
        assert_eq!(dynenv.node_value("pool"), Some(3.0));
        assert_eq!(dynenv.default_die(), None);
    }

    #[test]
    fn empty_snapshot_reads_as_all_none() {
        let s: BTreeMap<String, u64> = BTreeMap::new();
        let env = SnapshotEnv::new(&s, None);
        assert_eq!(env.node_value("pool"), None);
    }
}
