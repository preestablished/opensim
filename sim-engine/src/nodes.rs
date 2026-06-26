//! Runtime node behaviours for the M1 node set (an automatic `source` and a
//! `pool`), expressed as the two-phase snapshot / stage / commit operations the
//! step loop drives.
//!
//! These types hold the *runtime* state of a node during a run, distinct from
//! the static [`crate::model`] definitions parsed from JSON. Keeping node state
//! here (and step orchestration in [`crate::engine`]) means the engine bead
//! sequences the phases without re-deriving per-node semantics.
//!
//! The behaviours are pinned by `sim-spec/docs/contract-m1.md` §2:
//!
//! * **Source** — `activationMode: automatic`, so it fires every executed step.
//!   It is *push-out only* with an *unlimited internal supply*: it never
//!   depletes and never stalls, emitting exactly the resolved flow rate `r`
//!   units into its target during the stage phase. A source therefore carries
//!   no held state.
//! * **Pool** — holds non-negative integer resources keyed by the implicit
//!   `"default"` color. Its value is the sum of those per-color counts (just the
//!   `default` count in M1). A pool never fires and pushes nothing; at commit it
//!   gains the net inbound delivered to it during the step. There is no capacity
//!   limit in M1, so inbound is never clamped.
//!
//! ## Two-phase discipline
//!
//! Within a step the engine: reads pre-step values (snapshot, [`PoolState::value`]),
//! routes each source's emission into its target ([`SourceState::emit`] →
//! [`PoolState::stage_inbound`]), then applies every pool's staged inbound
//! ([`PoolState::commit`]). Staging never changes a pool's observable value
//! until commit, so all stage computations within a step see consistent
//! pre-step values regardless of order.

use crate::model::Node;

/// Runtime state of a single node during a run.
///
/// Constructed from a [`Node`] via [`NodeState::from_model`]; the engine keeps
/// one per node id and drives the phases on it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NodeState {
    /// An automatic source (no held state).
    Source(SourceState),
    /// A pool with held resources.
    Pool(PoolState),
}

impl NodeState {
    /// Build the runtime state for a model node: a source starts stateless, a
    /// pool starts at its initial `resources["default"]` count.
    pub fn from_model(node: &Node) -> Self {
        match node {
            Node::Source(_) => NodeState::Source(SourceState::new()),
            Node::Pool(p) => NodeState::Pool(PoolState::new(p.resources.default)),
        }
    }
}

/// Runtime state of a `source`.
///
/// A source has an unlimited internal supply and holds nothing, so this is a
/// zero-sized marker — its behaviour is entirely captured by [`SourceState::emit`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SourceState;

impl SourceState {
    /// Create a source's runtime state.
    pub fn new() -> Self {
        SourceState
    }

    /// The number of units this source emits into a target during one executed
    /// step for an outgoing connection whose resolved flow rate is `rate`.
    ///
    /// Because the supply is unlimited and the source never stalls, this is
    /// always exactly `rate` (M1 has no contention or depletion to reduce it).
    pub fn emit(&self, rate: u64) -> u64 {
        rate
    }
}

/// Runtime state of a `pool`.
///
/// Holds the current `"default"`-color count plus the inbound units staged for
/// the current step. The two are kept separate so a pool's observable
/// [`value`](PoolState::value) does not change mid-step; staged inbound is folded
/// in only at [`commit`](PoolState::commit).
// Deliberately not `Copy`: this is mutable runtime state, and `Copy` would let
// `let p = pool; p.commit();` silently mutate a throwaway copy instead of the
// pool the engine is tracking.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PoolState {
    /// Current held count for the implicit `"default"` color.
    default: u64,
    /// Inbound units received this step, applied (and cleared) at commit.
    staged_inbound: u64,
}

impl PoolState {
    /// Create a pool's runtime state starting at `initial` held units.
    pub fn new(initial: u64) -> Self {
        PoolState {
            default: initial,
            staged_inbound: 0,
        }
    }

    /// The pool's current value — the sum of its per-color counts, which in M1
    /// is just the `"default"` count. This is the value read at snapshot time
    /// and recorded in the output series; it reflects only *committed* state.
    pub fn value(&self) -> u64 {
        self.default
    }

    /// Stage `units` of inbound resource for this step (the source's emission).
    ///
    /// Accumulates so multiple inbound deliveries within a step sum to the net
    /// inbound; because addition of non-negative units is commutative, the
    /// accumulated total is independent of the order the engine stages emissions.
    /// Does not change [`value`](PoolState::value) until [`commit`](PoolState::commit). The add
    /// saturates rather than panicking on overflow; this is not an M1 "capacity
    /// clamp" (capacity is out of scope) but plain `u64` overflow safety,
    /// unreachable for realistic M1 runs.
    pub fn stage_inbound(&mut self, units: u64) {
        self.staged_inbound = self.staged_inbound.saturating_add(units);
    }

    /// Apply the inbound staged this step to the held count and clear the stage.
    ///
    /// After commit the pool's value has risen by the net inbound delivered this
    /// step (no capacity clamp in M1). Saturating for overflow safety, as above.
    pub fn commit(&mut self) {
        self.default = self.default.saturating_add(self.staged_inbound);
        self.staged_inbound = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::load;

    #[test]
    fn pool_starts_at_initial_and_reads_default_count() {
        let p = PoolState::new(0);
        assert_eq!(p.value(), 0);
        let p = PoolState::new(7);
        assert_eq!(p.value(), 7);
    }

    #[test]
    fn source_emits_exactly_the_rate() {
        let s = SourceState::new();
        assert_eq!(s.emit(0), 0);
        assert_eq!(s.emit(1), 1);
        assert_eq!(s.emit(13), 13);
    }

    #[test]
    fn stage_then_commit_raises_pool_by_rate() {
        // The acceptance case: a source staged against a pool, committed once,
        // raises the pool by r.
        let source = SourceState::new();
        let mut pool = PoolState::new(0);
        let r = 1;
        pool.stage_inbound(source.emit(r));
        // Two-phase: value is unchanged until commit.
        assert_eq!(pool.value(), 0);
        pool.commit();
        assert_eq!(pool.value(), 1);
    }

    #[test]
    fn staging_does_not_change_value_until_commit() {
        let mut pool = PoolState::new(5);
        pool.stage_inbound(3);
        assert_eq!(
            pool.value(),
            5,
            "staged inbound must not be observable pre-commit"
        );
        pool.commit();
        assert_eq!(pool.value(), 8);
    }

    #[test]
    fn multiple_stages_accumulate_net_inbound() {
        let mut pool = PoolState::new(0);
        pool.stage_inbound(2);
        pool.stage_inbound(3);
        pool.commit();
        assert_eq!(pool.value(), 5);
    }

    #[test]
    fn commit_clears_staging_so_idle_step_is_a_noop() {
        let mut pool = PoolState::new(4);
        pool.stage_inbound(1);
        pool.commit();
        assert_eq!(pool.value(), 5);
        // A subsequent step with no inbound leaves the value unchanged.
        pool.commit();
        assert_eq!(pool.value(), 5);
    }

    #[test]
    fn tap_and_bucket_five_steps_yields_series_baseline_plus_one_per_step() {
        // Drive the M1 single-source topology by hand to confirm the node
        // behaviours compose into the golden [0,1,2,3,4,5] series.
        let mut pool = PoolState::new(0);
        let source = SourceState::new();
        let rate = 1;

        let mut series = vec![pool.value()]; // step 0 baseline
        for _ in 1..=5 {
            pool.stage_inbound(source.emit(rate)); // stage phase
            pool.commit(); // commit phase
            series.push(pool.value()); // record
        }
        assert_eq!(series, vec![0, 1, 2, 3, 4, 5]);
    }

    #[test]
    fn rate_three_from_initial_two_follows_the_rule_not_the_golden_array() {
        // Generalize beyond tap & bucket: pool starts at 2, rate 3, four steps.
        // Implementing the rule (not curve-fitting [0,1,2,3,4,5]) gives
        // 2, 5, 8, 11, 14.
        let mut pool = PoolState::new(2);
        let source = SourceState::new();
        let rate = 3;

        let mut series = vec![pool.value()];
        for _ in 1..=4 {
            pool.stage_inbound(source.emit(rate));
            pool.commit();
            series.push(pool.value());
        }
        assert_eq!(series, vec![2, 5, 8, 11, 14]);
    }

    #[test]
    fn stage_inbound_saturates_instead_of_overflowing() {
        // Overflow safety (not an M1 capacity clamp): staging past u64::MAX
        // saturates rather than panicking in debug builds.
        let mut pool = PoolState::new(u64::MAX - 1);
        pool.stage_inbound(10);
        pool.commit();
        assert_eq!(pool.value(), u64::MAX);
    }

    #[test]
    fn from_model_initializes_pool_and_source_state() {
        let diagram = load(
            r#"{
              "version": 1,
              "nodes": [
                { "id": "src", "type": "source", "activationMode": "automatic" },
                { "id": "pool", "type": "pool", "showInChart": true, "resources": { "default": 4 } }
              ],
              "connections": [
                { "id": "c1", "kind": "resource", "originId": "src", "targetId": "pool", "label": "2" }
              ]
            }"#,
        )
        .expect("valid diagram loads");

        for node in &diagram.nodes {
            match NodeState::from_model(node) {
                NodeState::Source(s) => {
                    assert!(node.is_source());
                    assert_eq!(s.emit(2), 2);
                }
                NodeState::Pool(p) => {
                    assert!(node.is_pool());
                    assert_eq!(p.value(), 4);
                }
            }
        }
    }
}
