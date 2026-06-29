//! Runtime node behaviours for the M1 node set (automatic `source` and `drain`
//! nodes plus `pool`, `converter`, and `delay`), expressed as the two-phase
//! snapshot / stage / commit operations the step loop drives.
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
//! * **Drain** — `activationMode: automatic`, so it pulls every executed step.
//!   It is *pull-in only* and destroys pulled units, carrying no held state.
//! * **Converter** — `activationMode: automatic`, so it pulls from one pool,
//!   keeps a committed per-run buffer, and produces to one output pool in the
//!   same step after all converter connection labels have been resolved.
//! * **Delay** — `activationMode: automatic`, so it admits from one pool,
//!   holds each admitted cohort for the output connection's fixed number of
//!   steps, and releases matured cohorts during the post-flow phase.
//! * **Pool** — holds non-negative integer resources keyed by the implicit
//!   `"default"` color. Its value is the sum of those per-color counts (just the
//!   `default` count in M1). At commit it gains staged inbound and loses staged
//!   outbound pulls, defensively clamping capacity-limited pools to their
//!   configured maximum.
//!
//! ## Two-phase discipline
//!
//! Within a step the engine: reads pre-step values (snapshot, [`PoolState::value`]),
//! routes each source's emission into its target ([`SourceState::emit`] →
//! [`PoolState::stage_inbound`]), routes each drain/converter pull out of its
//! source pool ([`PoolState::stage_outbound`]), stages converter production,
//! then applies every pool's staged net delta ([`PoolState::commit`]). Staging
//! never changes a pool's observable value until commit, so all stage
//! computations within a step see consistent pre-step values regardless of
//! order.

use std::collections::VecDeque;

use crate::model::{Node, OverflowAction};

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
    /// An automatic drain (no held state).
    Drain(DrainState),
    /// An automatic converter with a carried buffer.
    Converter(ConverterState),
    /// An automatic temporal buffer with carried cohorts.
    Delay(DelayState),
    /// An end condition carries no runtime state.
    EndCondition(EndConditionState),
    /// A passive register with its computed value for the current step.
    Register(RegisterState),
}

impl NodeState {
    /// Build the runtime state for a model node: a source starts stateless, a
    /// pool starts at its initial `resources["default"]` count.
    pub fn from_model(node: &Node) -> Self {
        match node {
            Node::Source(_) => NodeState::Source(SourceState::new()),
            Node::Pool(p) => NodeState::Pool(PoolState::new(
                p.resources.default,
                p.capacity,
                p.overflow_action,
            )),
            Node::Drain(_) => NodeState::Drain(DrainState::new()),
            Node::Converter(_) => NodeState::Converter(ConverterState::new()),
            Node::Delay(_) => NodeState::Delay(DelayState::new()),
            Node::EndCondition(_) => NodeState::EndCondition(EndConditionState::new()),
            Node::Register(_) => NodeState::Register(RegisterState::new()),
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

/// Runtime state of a `drain`.
///
/// A drain destroys pulled units and holds nothing, so this is a zero-sized
/// marker. Pull amounts are computed by the engine from the source pool's
/// start-of-step snapshot.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DrainState;

impl DrainState {
    /// Create a drain's runtime state.
    pub fn new() -> Self {
        DrainState
    }
}

/// Runtime state of an `endCondition`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct EndConditionState;

impl EndConditionState {
    /// Create an endCondition's runtime state.
    pub fn new() -> Self {
        EndConditionState
    }
}

/// Runtime state of a passive `register`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RegisterState {
    value: u64,
}

impl RegisterState {
    /// Create a register runtime state with its zero baseline.
    pub fn new() -> Self {
        RegisterState { value: 0 }
    }

    /// Current computed register value.
    pub fn value(&self) -> u64 {
        self.value
    }

    /// Replace the current computed register value.
    pub fn set_value(&mut self, value: u64) {
        self.value = value;
    }
}

/// Runtime state of a `converter`.
///
/// The buffer is committed state across steps and always starts at zero for a
/// new run. The other fields are per-step staging slots filled while the engine
/// visits connections in deterministic flow order, then consumed in the
/// converter phase before pool commit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConverterState {
    buffer: u64,
    staged_pulled: u64,
    input_rate: Option<u64>,
    output_rate: Option<u64>,
}

impl ConverterState {
    /// Create a converter's runtime state with an empty carried buffer.
    pub fn new() -> Self {
        ConverterState {
            buffer: 0,
            staged_pulled: 0,
            input_rate: None,
            output_rate: None,
        }
    }

    /// Current committed buffer, exposed for tests and diagnostics.
    pub fn buffer(&self) -> u64 {
        self.buffer
    }

    /// Record the resolved input rate for this step.
    pub fn stage_input_rate(&mut self, rate: u64) {
        self.input_rate = Some(rate);
    }

    /// Accept units pulled from the input pool into the converter's staged
    /// within-step buffer.
    pub fn accept_pulled(&mut self, units: u64) {
        self.staged_pulled = self.staged_pulled.saturating_add(units);
    }

    /// Record the resolved output rate for this step.
    pub fn stage_output_rate(&mut self, rate: u64) {
        self.output_rate = Some(rate);
    }

    /// Compute this step's requested output and commit the carried buffer.
    ///
    /// The input rate is both the pull cap and conversion requirement. A zero
    /// input rate never divides and never converts. Output acceptance is handled
    /// by the target pool; the buffer consumes every computed conversion.
    pub fn produce_and_commit(&mut self) -> u64 {
        let q = self.input_rate.unwrap_or(0);
        let p = self.output_rate.unwrap_or(0);
        let buffer_after = self.buffer.saturating_add(self.staged_pulled);
        let conversions = if q == 0 { 0 } else { buffer_after / q };
        self.buffer = buffer_after.saturating_sub(conversions.saturating_mul(q));
        self.staged_pulled = 0;
        self.input_rate = None;
        self.output_rate = None;
        conversions.saturating_mul(p)
    }
}

impl Default for ConverterState {
    fn default() -> Self {
        Self::new()
    }
}

/// Runtime state of a `delay`.
///
/// Cohorts are ordered by admission step. During a step, admissions are staged
/// separately; at delay commit the matured front cohort is released, then this
/// step's staged cohort is appended so it starts its countdown for future steps.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DelayState {
    cohorts: VecDeque<u64>,
    staged_admitted: u64,
}

impl DelayState {
    /// Create a delay runtime state with an empty per-run buffer.
    pub fn new() -> Self {
        DelayState {
            cohorts: VecDeque::new(),
            staged_admitted: 0,
        }
    }

    /// Stage units admitted during the current step.
    pub fn stage_admit(&mut self, units: u64) {
        self.staged_admitted = self.staged_admitted.saturating_add(units);
    }

    /// Release the cohort admitted `steps` commits earlier and advance time.
    pub fn commit(&mut self, steps: u64) -> u64 {
        let release = if self.cohorts.len() >= usize::try_from(steps).unwrap_or(usize::MAX) {
            self.cohorts.pop_front().unwrap_or(0)
        } else {
            0
        };
        self.cohorts.push_back(self.staged_admitted);
        self.staged_admitted = 0;
        release
    }

    /// Current in-process count, including this step's staged admission.
    pub fn in_process(&self) -> u64 {
        self.cohorts
            .iter()
            .copied()
            .fold(self.staged_admitted, u64::saturating_add)
    }
}

impl Default for DelayState {
    fn default() -> Self {
        Self::new()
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
    /// Optional maximum held count.
    capacity: Option<u64>,
    /// Capacity overflow behavior. Present only when `capacity` is present.
    overflow_action: Option<OverflowAction>,
    /// Inbound units received this step, applied (and cleared) at commit.
    staged_inbound: u64,
    /// Outbound units pulled by drains this step, applied (and cleared) at commit.
    staged_outbound: u64,
}

impl PoolState {
    /// Create a pool's runtime state starting at `initial` held units.
    pub fn new(
        initial: u64,
        capacity: Option<u64>,
        overflow_action: Option<OverflowAction>,
    ) -> Self {
        PoolState {
            default: initial,
            capacity,
            overflow_action: capacity.map(|_| overflow_action.unwrap_or(OverflowAction::Block)),
            staged_inbound: 0,
            staged_outbound: 0,
        }
    }

    /// The pool's current value — the sum of its per-color counts, which in M1
    /// is just the `"default"` count. This is the value read at snapshot time
    /// and recorded in the output series; it reflects only *committed* state.
    pub fn value(&self) -> u64 {
        self.default
    }

    /// The pool's capacity, if limited.
    pub fn capacity(&self) -> Option<u64> {
        self.capacity
    }

    /// Overflow behavior for a capacity-limited pool.
    pub fn overflow_action(&self) -> Option<OverflowAction> {
        self.overflow_action
    }

    /// Stage `units` of inbound resource for this step (the source's emission).
    ///
    /// Accumulates so multiple inbound deliveries within a step sum to the net
    /// inbound; because addition of non-negative units is commutative, the
    /// accumulated total is independent of the order the engine stages emissions.
    /// Does not change [`value`](PoolState::value) until [`commit`](PoolState::commit). The add
    /// saturates rather than panicking on overflow; capacity acceptance is
    /// pre-clamped by the engine before staging.
    pub fn stage_inbound(&mut self, units: u64) {
        self.staged_inbound = self.staged_inbound.saturating_add(units);
    }

    /// Stage `units` of outbound resource pulled by a drain this step.
    ///
    /// The engine computes the pull from the pool's start-of-step snapshot, so
    /// staging outbound does not change [`value`](PoolState::value) until commit.
    pub fn stage_outbound(&mut self, units: u64) {
        self.staged_outbound = self.staged_outbound.saturating_add(units);
    }

    /// Apply the staged net delta this step to the held count and clear staging.
    ///
    /// After commit the pool's value is `held + inbound - outbound`, floored at
    /// zero defensively and capped at `capacity` defensively. The engine
    /// pre-clamps inbound acceptance and computes outbound from the start-step
    /// snapshot for validated diagrams; these guards keep hand-constructed
    /// states from underflowing or exceeding capacity.
    pub fn commit(&mut self) {
        let committed = self
            .default
            .saturating_add(self.staged_inbound)
            .saturating_sub(self.staged_outbound);
        self.default = match self.capacity {
            Some(capacity) => committed.min(capacity),
            None => committed,
        };
        self.staged_inbound = 0;
        self.staged_outbound = 0;
    }

    /// Apply a signed node-modifier delta after resource commit.
    ///
    /// This updates the held count directly: negative results clamp at zero, while
    /// positive deltas bypass capacity/overflow staging because node modifiers are
    /// not resource deliveries.
    pub fn apply_modifier_delta(&mut self, delta: i64) {
        if delta >= 0 {
            self.default = self.default.saturating_add(delta as u64);
        } else {
            self.default = self.default.saturating_sub(delta.unsigned_abs());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::load;

    #[test]
    fn pool_starts_at_initial_and_reads_default_count() {
        let p = PoolState::new(0, None, None);
        assert_eq!(p.value(), 0);
        let p = PoolState::new(7, None, None);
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
        let mut pool = PoolState::new(0, None, None);
        let r = 1;
        pool.stage_inbound(source.emit(r));
        // Two-phase: value is unchanged until commit.
        assert_eq!(pool.value(), 0);
        pool.commit();
        assert_eq!(pool.value(), 1);
    }

    #[test]
    fn staging_does_not_change_value_until_commit() {
        let mut pool = PoolState::new(5, None, None);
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
        let mut pool = PoolState::new(0, None, None);
        pool.stage_inbound(2);
        pool.stage_inbound(3);
        pool.commit();
        assert_eq!(pool.value(), 5);
    }

    #[test]
    fn stage_outbound_subtracts_at_commit_only() {
        let mut pool = PoolState::new(5, None, None);
        pool.stage_outbound(3);
        assert_eq!(pool.value(), 5);
        pool.commit();
        assert_eq!(pool.value(), 2);
    }

    #[test]
    fn inbound_and_outbound_commit_as_net_delta() {
        let mut pool = PoolState::new(5, None, None);
        pool.stage_inbound(2);
        pool.stage_outbound(4);
        pool.commit();
        assert_eq!(pool.value(), 3);
    }

    #[test]
    fn outbound_commit_floors_at_zero_defensively() {
        let mut pool = PoolState::new(2, None, None);
        pool.stage_outbound(5);
        pool.commit();
        assert_eq!(pool.value(), 0);
    }

    #[test]
    fn commit_clears_staging_so_idle_step_is_a_noop() {
        let mut pool = PoolState::new(4, None, None);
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
        let mut pool = PoolState::new(0, None, None);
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
        let mut pool = PoolState::new(2, None, None);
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
        let mut pool = PoolState::new(u64::MAX - 1, None, None);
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
                { "id": "pool", "type": "pool", "showInChart": true, "resources": { "default": 4 }, "capacity": 9, "overflowAction": "drain" }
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
                    assert_eq!(p.capacity(), Some(9));
                    assert_eq!(p.overflow_action(), Some(OverflowAction::Drain));
                }
                NodeState::Drain(_) => assert!(node.is_drain()),
                NodeState::Converter(_) => assert!(node.is_converter()),
                NodeState::Delay(_) => assert!(node.is_delay()),
                NodeState::Register(_) => assert!(node.is_register()),
                NodeState::EndCondition(_) => assert!(node.is_end_condition()),
            }
        }
    }

    #[test]
    fn converter_buffers_until_it_can_produce() {
        let mut converter = ConverterState::new();
        converter.stage_input_rate(3);
        converter.stage_output_rate(1);
        converter.accept_pulled(2);
        assert_eq!(converter.produce_and_commit(), 0);
        assert_eq!(converter.buffer(), 2);

        converter.stage_input_rate(3);
        converter.stage_output_rate(1);
        converter.accept_pulled(2);
        assert_eq!(converter.produce_and_commit(), 1);
        assert_eq!(converter.buffer(), 1);
    }

    #[test]
    fn converter_zero_input_rate_never_divides() {
        let mut converter = ConverterState::new();
        converter.stage_input_rate(0);
        converter.stage_output_rate(10);
        converter.accept_pulled(0);
        assert_eq!(converter.produce_and_commit(), 0);
        assert_eq!(converter.buffer(), 0);
    }

    #[test]
    fn delay_releases_admitted_cohorts_after_fixed_steps() {
        let mut delay = DelayState::new();

        delay.stage_admit(1);
        assert_eq!(delay.commit(3), 0);
        assert_eq!(delay.in_process(), 1);

        delay.stage_admit(1);
        assert_eq!(delay.commit(3), 0);
        assert_eq!(delay.in_process(), 2);

        delay.stage_admit(1);
        assert_eq!(delay.commit(3), 0);
        assert_eq!(delay.in_process(), 3);

        delay.stage_admit(1);
        assert_eq!(delay.commit(3), 1);
        assert_eq!(delay.in_process(), 3);
    }

    #[test]
    fn capacity_pool_defaults_to_block_overflow() {
        let pool = PoolState::new(0, Some(3), None);
        assert_eq!(pool.capacity(), Some(3));
        assert_eq!(pool.overflow_action(), Some(OverflowAction::Block));
    }

    #[test]
    fn commit_clamps_to_capacity_defensively() {
        let mut pool = PoolState::new(2, Some(3), None);
        pool.stage_inbound(5);
        pool.commit();
        assert_eq!(pool.value(), 3);
    }

    #[test]
    fn modifier_delta_positive_updates_held_count_directly() {
        let mut pool = PoolState::new(2, None, None);
        pool.apply_modifier_delta(3);
        assert_eq!(pool.value(), 5);
    }

    #[test]
    fn modifier_delta_negative_clamps_at_zero() {
        let mut pool = PoolState::new(2, None, None);
        pool.apply_modifier_delta(-5);
        assert_eq!(pool.value(), 0);
    }

    #[test]
    fn modifier_delta_zero_is_noop() {
        let mut pool = PoolState::new(2, None, None);
        pool.apply_modifier_delta(0);
        assert_eq!(pool.value(), 2);
    }

    #[test]
    fn modifier_delta_positive_bypasses_capacity() {
        let mut pool = PoolState::new(2, Some(3), None);
        pool.apply_modifier_delta(5);
        assert_eq!(pool.value(), 7);
    }

    #[test]
    fn modifier_delta_does_not_interfere_with_staged_commit_clearing() {
        let mut pool = PoolState::new(4, None, None);
        pool.stage_inbound(3);
        pool.stage_outbound(1);
        pool.commit();
        assert_eq!(pool.value(), 6);

        pool.apply_modifier_delta(2);
        assert_eq!(pool.value(), 8);
        pool.commit();
        assert_eq!(pool.value(), 8);
    }

    #[test]
    fn modifier_delta_positive_saturates_at_u64_max() {
        let mut pool = PoolState::new(u64::MAX - 1, None, None);
        pool.apply_modifier_delta(i64::MAX);
        assert_eq!(pool.value(), u64::MAX);
    }

    #[test]
    fn modifier_delta_i64_min_clamps_at_zero() {
        let mut pool = PoolState::new(1, None, None);
        pool.apply_modifier_delta(i64::MIN);
        assert_eq!(pool.value(), 0);
    }
}
