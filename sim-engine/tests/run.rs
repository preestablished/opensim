//! End-to-end acceptance tests for `sim_engine::run` (bead sim-engine-xmm.7).
//!
//! Drives the full public API — `load` then `run` — and checks the golden tap &
//! bucket result plus the step-index, determinism, and mode-rejection rules.

use sim_engine::{load, load_value, run, run_multiple, EngineError, MultiRunParams, RunParams};
use sim_expression::Rng;

/// The canonical tap & bucket diagram from sim-spec/docs/contract-m1.md.
const TAP_AND_BUCKET: &str = r#"{
  "version": 1,
  "name": "tap & bucket",
  "nodes": [
    { "id": "src", "type": "source", "label": "Tap", "activationMode": "automatic" },
    { "id": "pool", "type": "pool", "label": "Bucket", "showInChart": true, "resources": { "default": 0 } }
  ],
  "connections": [
    { "id": "c1", "kind": "resource", "originId": "src", "targetId": "pool", "label": "1" }
  ]
}"#;

const BATHTUB_GROWTH: &str = r#"{
  "version": 1,
  "name": "bathtub growth",
  "nodes": [
    { "id": "src", "type": "source", "label": "Tap", "activationMode": "automatic" },
    { "id": "pool", "type": "pool", "label": "Tub", "showInChart": true, "resources": { "default": 0 } },
    { "id": "drain", "type": "drain", "label": "Drain", "activationMode": "automatic" }
  ],
  "connections": [
    { "id": "fill", "kind": "resource", "originId": "src", "targetId": "pool", "label": "2" },
    { "id": "empty", "kind": "resource", "originId": "pool", "targetId": "drain", "label": "1" }
  ]
}"#;

const BATHTUB_EQUILIBRIUM: &str = r#"{
  "version": 1,
  "name": "bathtub equilibrium",
  "nodes": [
    { "id": "src", "type": "source", "label": "Tap", "activationMode": "automatic" },
    { "id": "pool", "type": "pool", "label": "Tub", "showInChart": true, "resources": { "default": 0 } },
    { "id": "drain", "type": "drain", "label": "Drain", "activationMode": "automatic" }
  ],
  "connections": [
    { "id": "fill", "kind": "resource", "originId": "src", "targetId": "pool", "label": "1" },
    { "id": "empty", "kind": "resource", "originId": "pool", "targetId": "drain", "label": "1" }
  ]
}"#;

const BATHTUB_SATURATION: &str = r#"{
  "version": 1,
  "name": "bathtub saturation",
  "nodes": [
    { "id": "pool", "type": "pool", "label": "Tub", "showInChart": true, "resources": { "default": 1 } },
    { "id": "drain", "type": "drain", "label": "Drain", "activationMode": "automatic" }
  ],
  "connections": [
    { "id": "empty", "kind": "resource", "originId": "pool", "targetId": "drain", "label": "5" }
  ]
}"#;

const BATHTUB_DRAIN_ALL: &str = r#"{
  "version": 1,
  "name": "bathtub drain all",
  "nodes": [
    { "id": "pool", "type": "pool", "label": "Tub", "showInChart": true, "resources": { "default": 3 } },
    { "id": "drain", "type": "drain", "label": "Drain", "activationMode": "automatic" }
  ],
  "connections": [
    { "id": "empty", "kind": "resource", "originId": "pool", "targetId": "drain", "label": "all" }
  ]
}"#;

const POOL_TO_POOL_TRANSFER: &str = r#"{
  "version": 1,
  "name": "pool to pool transfer",
  "nodes": [
    { "id": "pool_a", "type": "pool", "label": "A", "showInChart": true, "resources": { "default": 7 } },
    { "id": "pool_b", "type": "pool", "label": "B", "showInChart": true, "resources": { "default": 0 } }
  ],
  "connections": [
    { "id": "pull", "kind": "resource", "originId": "pool_a", "targetId": "pool_b", "label": "1" }
  ]
}"#;

const CAPACITY_BLOCK: &str = r#"{
  "version": 1,
  "name": "capacity block",
  "nodes": [
    { "id": "pool_a", "type": "pool", "label": "A", "showInChart": true, "resources": { "default": 10 } },
    { "id": "pool_b", "type": "pool", "label": "B", "showInChart": true, "resources": { "default": 0 }, "capacity": 3, "overflowAction": "block" }
  ],
  "connections": [
    { "id": "pull", "kind": "resource", "originId": "pool_a", "targetId": "pool_b", "label": "5" }
  ]
}"#;

const CAPACITY_DRAIN: &str = r#"{
  "version": 1,
  "name": "capacity drain",
  "nodes": [
    { "id": "pool_a", "type": "pool", "label": "A", "showInChart": true, "resources": { "default": 10 } },
    { "id": "pool_b", "type": "pool", "label": "B", "showInChart": true, "resources": { "default": 0 }, "capacity": 3, "overflowAction": "drain" }
  ],
  "connections": [
    { "id": "pull", "kind": "resource", "originId": "pool_a", "targetId": "pool_b", "label": "5" }
  ]
}"#;

const SOURCE_CAPACITY_SATURATION: &str = r#"{
  "version": 1,
  "name": "source capacity saturation",
  "nodes": [
    { "id": "src", "type": "source", "label": "Tap", "activationMode": "automatic" },
    { "id": "pool", "type": "pool", "label": "Bucket", "showInChart": true, "resources": { "default": 0 }, "capacity": 5 }
  ],
  "connections": [
    { "id": "fill", "kind": "resource", "originId": "src", "targetId": "pool", "label": "2" }
  ]
}"#;

const CONVERTER_CHAIN: &str = r#"{
  "version": 1,
  "name": "converter chain",
  "nodes": [
    { "id": "tap", "type": "source", "activationMode": "automatic" },
    { "id": "raw", "type": "pool", "label": "Raw", "showInChart": true, "resources": { "default": 0 } },
    { "id": "conv", "type": "converter", "label": "Converter", "activationMode": "automatic" },
    { "id": "product", "type": "pool", "label": "Product", "showInChart": true, "resources": { "default": 0 } }
  ],
  "connections": [
    { "id": "fill", "kind": "resource", "originId": "tap", "targetId": "raw", "label": "2" },
    { "id": "convert_in", "kind": "resource", "originId": "raw", "targetId": "conv", "label": "3" },
    { "id": "convert_out", "kind": "resource", "originId": "conv", "targetId": "product", "label": "1" }
  ]
}"#;

const WIN_LOSE_RACE_END_CONDITION: &str = r#"{
  "version": 1,
  "name": "win/lose race",
  "nodes": [
    { "id": "srcA", "type": "source", "activationMode": "automatic" },
    { "id": "srcB", "type": "source", "activationMode": "automatic" },
    { "id": "poolA", "type": "pool", "showInChart": true, "resources": { "default": 0 } },
    { "id": "poolB", "type": "pool", "showInChart": true, "resources": { "default": 0 } },
    { "id": "ecA", "type": "endCondition" },
    { "id": "ecB", "type": "endCondition" }
  ],
  "connections": [
    { "id": "fillA", "kind": "resource", "originId": "srcA", "targetId": "poolA", "label": "2" },
    { "id": "fillB", "kind": "resource", "originId": "srcB", "targetId": "poolB", "label": "1" },
    { "id": "stopA", "kind": "state", "originId": "poolA", "targetId": "ecA", "label": ">=5" },
    { "id": "stopB", "kind": "state", "originId": "poolB", "targetId": "ecB", "label": ">=5" }
  ]
}"#;

fn params(mode: &str, seed: u64, steps: u64) -> RunParams {
    RunParams {
        mode: mode.to_string(),
        seed,
        steps,
    }
}

fn multi_params(seed: u64, steps: u64, iterations: u64) -> MultiRunParams {
    MultiRunParams {
        seed,
        steps,
        iterations,
    }
}

fn run_fixture(fixture_json: &str) -> serde_json::Value {
    let fixture: serde_json::Value = serde_json::from_str(fixture_json).unwrap();
    let diagram = load_value(fixture["diagram"].clone()).unwrap();
    let params: RunParams = serde_json::from_value(fixture["run"].clone()).unwrap();
    let result = run(&diagram, params).unwrap();
    serde_json::to_value(result).unwrap()
}

fn run_fixture_with_diagram(fixture_json: &str, diagram: serde_json::Value) -> serde_json::Value {
    let fixture: serde_json::Value = serde_json::from_str(fixture_json).unwrap();
    let diagram = load_value(diagram).unwrap();
    let params: RunParams = serde_json::from_value(fixture["run"].clone()).unwrap();
    let result = run(&diagram, params).unwrap();
    serde_json::to_value(result).unwrap()
}

fn fixture_expect(fixture_json: &str) -> serde_json::Value {
    serde_json::from_str::<serde_json::Value>(fixture_json).unwrap()["expect"].clone()
}

#[test]
fn golden_tap_and_bucket_run() {
    // The headline acceptance: run(tap & bucket, {quick, 0, 5}) -> pool [0..=5].
    let diagram = load(TAP_AND_BUCKET).unwrap();
    let result = run(&diagram, params("quick", 0, 5)).unwrap();

    assert_eq!(result.series().len(), 1, "only the pool is charted");
    assert_eq!(result.series()["pool"], vec![0, 1, 2, 3, 4, 5]);
}

#[test]
fn bathtub_growth_matches_sim_spec_golden() {
    let diagram = load(BATHTUB_GROWTH).unwrap();
    let result = run(&diagram, params("quick", 0, 5)).unwrap();
    assert_eq!(result.series().len(), 1, "only the pool is charted");
    assert_eq!(result.series()["pool"], vec![0, 2, 3, 4, 5, 6]);
}

#[test]
fn bathtub_equilibrium_matches_sim_spec_golden() {
    let diagram = load(BATHTUB_EQUILIBRIUM).unwrap();
    let result = run(&diagram, params("quick", 0, 5)).unwrap();
    assert_eq!(result.series()["pool"], vec![0, 1, 1, 1, 1, 1]);
}

#[test]
fn fixed_drain_saturates_at_start_snapshot() {
    let diagram = load(BATHTUB_SATURATION).unwrap();
    let result = run(&diagram, params("quick", 0, 3)).unwrap();
    assert_eq!(result.series()["pool"], vec![1, 0, 0, 0]);
}

#[test]
fn all_drain_empties_prefilled_pool_without_source_feed() {
    let diagram = load(BATHTUB_DRAIN_ALL).unwrap();
    let result = run(&diagram, params("quick", 0, 2)).unwrap();
    assert_eq!(result.series()["pool"], vec![3, 0, 0]);
}

#[test]
fn pool_to_pool_transfer_matches_sim_spec_golden() {
    let diagram = load(POOL_TO_POOL_TRANSFER).unwrap();
    let result = run(&diagram, params("quick", 0, 8)).unwrap();
    assert_eq!(result.series()["pool_a"], vec![7, 6, 5, 4, 3, 2, 1, 0, 0]);
    assert_eq!(result.series()["pool_b"], vec![0, 1, 2, 3, 4, 5, 6, 7, 7]);
}

#[test]
fn capacity_block_matches_sim_spec_golden() {
    let diagram = load(CAPACITY_BLOCK).unwrap();
    let result = run(&diagram, params("quick", 0, 3)).unwrap();
    assert_eq!(result.series()["pool_a"], vec![10, 7, 7, 7]);
    assert_eq!(result.series()["pool_b"], vec![0, 3, 3, 3]);
}

#[test]
fn capacity_drain_matches_sim_spec_golden() {
    let diagram = load(CAPACITY_DRAIN).unwrap();
    let result = run(&diagram, params("quick", 0, 3)).unwrap();
    assert_eq!(result.series()["pool_a"], vec![10, 5, 0, 0]);
    assert_eq!(result.series()["pool_b"], vec![0, 3, 3, 3]);
}

#[test]
fn source_capacity_saturation_matches_sim_spec_golden() {
    let diagram = load(SOURCE_CAPACITY_SATURATION).unwrap();
    let result = run(&diagram, params("quick", 0, 5)).unwrap();
    assert_eq!(result.series()["pool"], vec![0, 2, 4, 5, 5, 5]);
}

#[test]
fn converter_chain_matches_sim_spec_golden() {
    let diagram = load(CONVERTER_CHAIN).unwrap();
    let result = run(&diagram, params("quick", 0, 6)).unwrap();
    assert_eq!(result.series()["raw"], vec![0, 2, 2, 2, 2, 2, 2]);
    assert_eq!(result.series()["product"], vec![0, 0, 0, 1, 2, 2, 3]);
}

#[test]
fn converter_waits_then_converts_from_carried_buffer() {
    let diagram = load(
        r#"{
          "version": 1,
          "nodes": [
            { "id": "tap", "type": "source", "activationMode": "automatic" },
            { "id": "raw", "type": "pool", "showInChart": true, "resources": { "default": 0 } },
            { "id": "conv", "type": "converter", "activationMode": "automatic" },
            { "id": "product", "type": "pool", "showInChart": true, "resources": { "default": 0 } }
          ],
          "connections": [
            { "id": "fill", "kind": "resource", "originId": "tap", "targetId": "raw", "label": "1" },
            { "id": "in", "kind": "resource", "originId": "raw", "targetId": "conv", "label": "2" },
            { "id": "out", "kind": "resource", "originId": "conv", "targetId": "product", "label": "5" }
          ]
        }"#,
    )
    .unwrap();
    let result = run(&diagram, params("quick", 0, 4)).unwrap();
    assert_eq!(result.series()["raw"], vec![0, 1, 1, 1, 1]);
    assert_eq!(result.series()["product"], vec![0, 0, 0, 5, 5]);
}

#[test]
fn converter_zero_input_rate_is_idle() {
    let diagram = load(
        r#"{
          "version": 1,
          "nodes": [
            { "id": "raw", "type": "pool", "showInChart": true, "resources": { "default": 5 } },
            { "id": "conv", "type": "converter", "activationMode": "automatic" },
            { "id": "product", "type": "pool", "showInChart": true, "resources": { "default": 0 } }
          ],
          "connections": [
            { "id": "in", "kind": "resource", "originId": "raw", "targetId": "conv", "label": "0" },
            { "id": "out", "kind": "resource", "originId": "conv", "targetId": "product", "label": "5" }
          ]
        }"#,
    )
    .unwrap();
    let result = run(&diagram, params("quick", 0, 3)).unwrap();
    assert_eq!(result.series()["raw"], vec![5, 5, 5, 5]);
    assert_eq!(result.series()["product"], vec![0, 0, 0, 0]);
}

#[test]
fn delay_parallel_pipeline_matches_sim_spec_golden() {
    const FIXTURE: &str = include_str!("../../sim-spec/fixtures/delay-parallel-pipeline.json");
    let out = run_fixture(FIXTURE);
    assert_eq!(out, fixture_expect(FIXTURE));
    assert_eq!(
        out["series"]["inbox"],
        serde_json::json!([5, 4, 3, 2, 1, 0, 0, 0, 0])
    );
    assert_eq!(
        out["series"]["dly"],
        serde_json::json!([0, 1, 2, 3, 3, 3, 2, 1, 0])
    );
    assert_eq!(
        out["series"]["outbox"],
        serde_json::json!([0, 0, 0, 0, 1, 2, 3, 4, 5])
    );
}

#[test]
fn win_lose_race_end_condition_matches_contract() {
    let diagram = load(WIN_LOSE_RACE_END_CONDITION).unwrap();
    let result = run(&diagram, params("quick", 0, 10)).unwrap();
    assert_eq!(result.series()["poolA"], vec![0, 2, 4, 6]);
    assert_eq!(result.series()["poolB"], vec![0, 1, 2, 3]);
    assert_eq!(result.end_condition_id(), Some("ecA"));
    assert_eq!(
        serde_json::to_value(&result).unwrap(),
        serde_json::json!({
            "series": {
                "poolA": [0, 2, 4, 6],
                "poolB": [0, 1, 2, 3]
            },
            "endConditionId": "ecA"
        })
    );
}

#[test]
fn no_end_condition_fires_records_full_series_without_end_condition_id() {
    let diagram = load(
        r#"{
          "version": 1,
          "nodes": [
            { "id": "src", "type": "source", "activationMode": "automatic" },
            { "id": "pool", "type": "pool", "showInChart": true, "resources": { "default": 0 } },
            { "id": "ec", "type": "endCondition" }
          ],
          "connections": [
            { "id": "fill", "kind": "resource", "originId": "src", "targetId": "pool", "label": "1" },
            { "id": "stop", "kind": "state", "originId": "pool", "targetId": "ec", "label": ">10" }
          ]
        }"#,
    )
    .unwrap();
    let result = run(&diagram, params("quick", 0, 3)).unwrap();
    assert_eq!(result.series()["pool"], vec![0, 1, 2, 3]);
    assert_eq!(result.end_condition_id(), None);
    assert_eq!(
        serde_json::to_string(&result).unwrap(),
        r#"{"series":{"pool":[0,1,2,3]}}"#
    );
}

#[test]
fn simultaneous_end_conditions_tie_break_by_smallest_node_id() {
    let diagram = load(
        r#"{
          "version": 1,
          "nodes": [
            { "id": "src", "type": "source", "activationMode": "automatic" },
            { "id": "pool", "type": "pool", "showInChart": true, "resources": { "default": 0 } },
            { "id": "zEnd", "type": "endCondition" },
            { "id": "aEnd", "type": "endCondition" }
          ],
          "connections": [
            { "id": "fill", "kind": "resource", "originId": "src", "targetId": "pool", "label": "1" },
            { "id": "stopZ", "kind": "state", "originId": "pool", "targetId": "zEnd", "label": ">=1" },
            { "id": "stopA", "kind": "state", "originId": "pool", "targetId": "aEnd", "label": ">=1" }
          ]
        }"#,
    )
    .unwrap();
    let result = run(&diagram, params("quick", 0, 5)).unwrap();
    assert_eq!(result.series()["pool"], vec![0, 1]);
    assert_eq!(result.end_condition_id(), Some("aEnd"));
}

#[test]
fn dice_d6_source_matches_sim_spec_golden() {
    const FIXTURE: &str = include_str!("../../sim-spec/fixtures/dice-d6-source.json");
    assert_eq!(run_fixture(FIXTURE), fixture_expect(FIXTURE));
}

#[test]
fn dice_2d6_source_matches_sim_spec_golden() {
    const FIXTURE: &str = include_str!("../../sim-spec/fixtures/dice-2d6-source.json");
    assert_eq!(run_fixture(FIXTURE), fixture_expect(FIXTURE));
}

#[test]
fn dice_bare_d_uses_diagram_default_die() {
    const FIXTURE: &str = include_str!("../../sim-spec/fixtures/dice-bare-d.json");
    assert_eq!(run_fixture(FIXTURE), fixture_expect(FIXTURE));
}

#[test]
fn dice_draw_order_two_pools_matches_sim_spec_golden() {
    const FIXTURE: &str = include_str!("../../sim-spec/fixtures/dice-draw-order-two-pools.json");
    assert_eq!(run_fixture(FIXTURE), fixture_expect(FIXTURE));
}

#[test]
fn dice_draw_order_mixed_matches_sim_spec_golden() {
    const FIXTURE: &str = include_str!("../../sim-spec/fixtures/dice-draw-order-mixed.json");
    assert_eq!(run_fixture(FIXTURE), fixture_expect(FIXTURE));
}

#[test]
fn activator_source_threshold_matches_sim_spec_golden() {
    const FIXTURE: &str = include_str!("../../sim-spec/fixtures/activator-source-threshold.json");
    assert_eq!(run_fixture(FIXTURE), fixture_expect(FIXTURE));
}

#[test]
fn activator_drain_gate_matches_sim_spec_golden() {
    const FIXTURE: &str = include_str!("../../sim-spec/fixtures/activator-drain-gate.json");
    assert_eq!(run_fixture(FIXTURE), fixture_expect(FIXTURE));
}

#[test]
fn activator_conjunction_matches_sim_spec_golden() {
    const FIXTURE: &str = include_str!("../../sim-spec/fixtures/activator-conjunction.json");
    assert_eq!(run_fixture(FIXTURE), fixture_expect(FIXTURE));
}

#[test]
fn passive_register_end_condition_matches_sim_spec_golden() {
    const FIXTURE: &str =
        include_str!("../../sim-spec/fixtures/passive-register-end-condition.json");
    let out = run_fixture(FIXTURE);
    assert_eq!(out, fixture_expect(FIXTURE));
    assert_eq!(out["series"]["p"], serde_json::json!([0, 1, 2, 3, 4, 5, 6]));
    assert_eq!(out["series"]["q"], serde_json::json!([5, 4, 3, 2, 1, 0, 0]));
    assert_eq!(
        out["series"]["reg"],
        serde_json::json!([0, 0, 0, 0, 0, 0, 1])
    );
    assert_eq!(out["endConditionId"], serde_json::json!("done"));
}

#[test]
fn passive_register_reads_start_of_step_not_post_commit() {
    const FIXTURE: &str =
        include_str!("../../sim-spec/fixtures/passive-register-end-condition.json");
    let fixture: serde_json::Value = serde_json::from_str(FIXTURE).unwrap();
    let diagram = load_value(fixture["diagram"].clone()).unwrap();
    let result = run(&diagram, params("quick", 0, 5)).unwrap();

    assert_eq!(result.series()["p"], vec![0, 1, 2, 3, 4, 5]);
    assert_eq!(result.series()["q"], vec![5, 4, 3, 2, 1, 0]);
    assert_eq!(result.series()["reg"], vec![0, 0, 0, 0, 0, 0]);
    assert_eq!(result.end_condition_id(), None);
}

#[test]
fn passive_register_can_gate_source_activator() {
    let diagram = load(
        r#"{
          "version": 1,
          "nodes": [
            { "id": "clock", "type": "source", "activationMode": "automatic" },
            { "id": "p", "type": "pool", "showInChart": true, "resources": { "default": 0 } },
            { "id": "reg", "type": "register", "mode": "passive", "formula": "a>=2", "showInChart": true },
            { "id": "gated", "type": "source", "activationMode": "automatic" },
            { "id": "out", "type": "pool", "showInChart": true, "resources": { "default": 0 } }
          ],
          "connections": [
            { "id": "tick", "kind": "resource", "originId": "clock", "targetId": "p", "label": "1" },
            { "id": "p_reg", "kind": "state", "originId": "p", "targetId": "reg", "label": "a" },
            { "id": "reg_gate", "kind": "state", "originId": "reg", "targetId": "gated", "label": ">=1" },
            { "id": "gated_out", "kind": "resource", "originId": "gated", "targetId": "out", "label": "1" }
          ]
        }"#,
    )
    .unwrap();

    let result = run(&diagram, params("quick", 0, 4)).unwrap();
    assert_eq!(result.series()["p"], vec![0, 1, 2, 3, 4]);
    assert_eq!(result.series()["reg"], vec![0, 0, 0, 1, 1]);
    assert_eq!(result.series()["out"], vec![0, 0, 0, 1, 2]);
}

#[test]
fn inhibited_dice_source_draws_only_after_activator_passes() {
    let diagram = load(
        r#"{
          "version": 1,
          "nodes": [
            { "id": "feeder", "type": "source", "activationMode": "automatic" },
            { "id": "gauge", "type": "pool", "showInChart": true, "resources": { "default": 0 } },
            { "id": "dice", "type": "source", "activationMode": "automatic" },
            { "id": "out", "type": "pool", "showInChart": true, "resources": { "default": 0 } }
          ],
          "connections": [
            { "id": "a_fill_gauge", "kind": "resource", "originId": "feeder", "targetId": "gauge", "label": "1" },
            { "id": "gate_dice", "kind": "state", "originId": "gauge", "targetId": "dice", "label": ">=2" },
            { "id": "z_dice_out", "kind": "resource", "originId": "dice", "targetId": "out", "label": "D6" }
          ]
        }"#,
    )
    .unwrap();
    let result = run(&diagram, params("quick", 0, 5)).unwrap();
    assert_eq!(result.series()["gauge"], vec![0, 1, 2, 3, 4, 5]);
    assert_eq!(
        result.series()["out"],
        vec![0, 0, 0, 2, 3, 5],
        "the first post-activation rolls must be the seed's first D6 draws"
    );
}

#[test]
fn dice_runs_are_deterministic_for_same_diagram_and_seed() {
    const FIXTURE: &str = include_str!("../../sim-spec/fixtures/dice-2d6-source.json");
    assert_eq!(run_fixture(FIXTURE), run_fixture(FIXTURE));
}

#[test]
fn dice_draw_order_two_pools_ignores_source_array_order() {
    const FIXTURE: &str = include_str!("../../sim-spec/fixtures/dice-draw-order-two-pools.json");
    let fixture: serde_json::Value = serde_json::from_str(FIXTURE).unwrap();
    let mut diagram = fixture["diagram"].clone();
    diagram["nodes"].as_array_mut().unwrap().reverse();
    diagram["connections"].as_array_mut().unwrap().reverse();

    assert_eq!(
        run_fixture_with_diagram(FIXTURE, diagram),
        fixture_expect(FIXTURE)
    );
}

#[test]
fn dice_draw_order_mixed_is_global_across_endpoint_categories() {
    const FIXTURE: &str = include_str!("../../sim-spec/fixtures/dice-draw-order-mixed.json");
    let fixture: serde_json::Value = serde_json::from_str(FIXTURE).unwrap();
    let mut diagram = fixture["diagram"].clone();
    diagram["nodes"].as_array_mut().unwrap().reverse();
    diagram["connections"].as_array_mut().unwrap().reverse();

    assert_eq!(
        run_fixture_with_diagram(FIXTURE, diagram),
        fixture_expect(FIXTURE)
    );
}

#[test]
fn node_modifier_integer_matches_sim_spec_golden() {
    const FIXTURE: &str = include_str!("../../sim-spec/fixtures/node-modifier-integer.json");
    assert_eq!(run_fixture(FIXTURE), fixture_expect(FIXTURE));
}

#[test]
fn node_modifier_fractional_matches_sim_spec_golden() {
    const FIXTURE: &str = include_str!("../../sim-spec/fixtures/node-modifier-fractional.json");
    assert_eq!(run_fixture(FIXTURE), fixture_expect(FIXTURE));
}

#[test]
fn forward_trigger_fixture_matches_sim_spec_golden() {
    const FIXTURE: &str = include_str!("../../sim-spec/fixtures/trigger-fires-passive-drain.json");
    let out = run_fixture(FIXTURE);
    assert_eq!(out, fixture_expect(FIXTURE));
    assert_eq!(
        out["series"]["r"],
        serde_json::json!([5, 4, 3, 2, 1, 0, 0, 0])
    );
    assert_eq!(
        out["series"]["m"],
        serde_json::json!([0, 1, 2, 3, 4, 5, 5, 5])
    );
    assert_eq!(
        out["series"]["t"],
        serde_json::json!([12, 10, 8, 6, 4, 2, 2, 2])
    );
}

#[test]
fn reverse_trigger_fixture_matches_sim_spec_golden() {
    const FIXTURE: &str =
        include_str!("../../sim-spec/fixtures/reverse-trigger-on-unsatisfied-pull.json");
    let out = run_fixture(FIXTURE);
    assert_eq!(out, fixture_expect(FIXTURE));
    assert_eq!(
        out["series"]["r"],
        serde_json::json!([5, 4, 3, 2, 1, 0, 0, 0, 0])
    );
    assert_eq!(
        out["series"]["m"],
        serde_json::json!([0, 1, 2, 3, 4, 5, 5, 5, 5])
    );
    assert_eq!(
        out["series"]["t"],
        serde_json::json!([12, 12, 12, 12, 12, 12, 10, 8, 6])
    );
}

#[test]
fn passive_drain_never_fires_without_trigger_when_run_directly() {
    use sim_engine::model::{
        ActivationMode, Connection, ConnectionKind, Diagram, DrainNode, Node, PoolNode, Resources,
    };

    let diagram = Diagram {
        version: 1,
        id: None,
        name: None,
        default_die: None,
        nodes: vec![
            Node::Pool(PoolNode {
                id: "pool".to_string(),
                label: None,
                show_in_chart: true,
                resources: Resources { default: 5 },
                capacity: None,
                overflow_action: None,
            }),
            Node::Drain(DrainNode {
                id: "drain".to_string(),
                label: None,
                activation_mode: ActivationMode::Passive,
                show_in_chart: None,
            }),
        ],
        connections: vec![Connection {
            id: "empty".to_string(),
            kind: ConnectionKind::Resource,
            origin_id: "pool".to_string(),
            target_id: "drain".to_string(),
            label: "2".to_string(),
        }],
    };

    let result = run(&diagram, params("quick", 0, 3)).unwrap();
    assert_eq!(result.series()["pool"], vec![5, 5, 5, 5]);
}

#[test]
fn engine_of_growth_label_modifier_matches_sim_spec_golden() {
    const FIXTURE: &str = include_str!("../../sim-spec/fixtures/engine-of-growth.json");
    assert_eq!(run_fixture(FIXTURE), fixture_expect(FIXTURE));
}

#[test]
fn integer_node_modifier_accumulates_from_origin_delta_each_step() {
    let diagram = load(
        r#"{
          "version": 1,
          "nodes": [
            { "id": "src", "type": "source", "activationMode": "automatic" },
            { "id": "origin", "type": "pool", "showInChart": true, "resources": { "default": 0 } },
            { "id": "acc", "type": "pool", "showInChart": true, "resources": { "default": 1 } }
          ],
          "connections": [
            { "id": "feed_origin", "kind": "resource", "originId": "src", "targetId": "origin", "label": "2" },
            { "id": "mod_acc", "kind": "state", "originId": "origin", "targetId": "acc", "label": "+3" }
          ]
        }"#,
    )
    .unwrap();

    let mut expected_origin = vec![0];
    let mut expected_acc = vec![1];
    let (mut origin, mut acc) = (0, 1);
    for _ in 0..4 {
        let delta_s = 2;
        origin += delta_s;
        acc += delta_s * 3;
        expected_origin.push(origin);
        expected_acc.push(acc);
    }

    let result = run(&diagram, params("quick", 0, 4)).unwrap();
    assert_eq!(result.series()["origin"], expected_origin);
    assert_eq!(result.series()["acc"], expected_acc);
}

#[test]
fn fractional_node_modifier_anchors_and_fallback_are_visible_in_run_output() {
    let diagram = load(
        r#"{
          "version": 1,
          "nodes": [
            { "id": "src", "type": "source", "activationMode": "automatic" },
            { "id": "origin", "type": "pool", "showInChart": true, "resources": { "default": 0 } },
            { "id": "anchor_down", "type": "pool", "showInChart": true, "resources": { "default": 6 } },
            { "id": "anchor_same", "type": "pool", "showInChart": true, "resources": { "default": 4 } },
            { "id": "fallback", "type": "pool", "showInChart": true, "resources": { "default": 0 } }
          ],
          "connections": [
            { "id": "feed_origin", "kind": "resource", "originId": "src", "targetId": "origin", "label": "1" },
            { "id": "mod_anchor_down", "kind": "state", "originId": "origin", "targetId": "anchor_down", "label": "-2/4" },
            { "id": "mod_anchor_same", "kind": "state", "originId": "origin", "targetId": "anchor_same", "label": "+1/3" },
            { "id": "mod_fallback", "kind": "state", "originId": "origin", "targetId": "fallback", "label": "+3/2" }
          ]
        }"#,
    )
    .unwrap();

    let mut expected_origin = vec![0];
    let mut expected_anchor_down = vec![6];
    let mut expected_anchor_same = vec![4];
    let mut expected_fallback = vec![0];
    let (mut origin, mut anchor_down, mut anchor_same, mut fallback) = (0, 6, 4, 0);
    for _ in 0..3 {
        let delta_s = 1;
        origin += delta_s;
        anchor_down += -2;
        anchor_same += 0;
        fallback += delta_s * 3 / 2;
        expected_origin.push(origin);
        expected_anchor_down.push(anchor_down);
        expected_anchor_same.push(anchor_same);
        expected_fallback.push(fallback);
    }

    let result = run(&diagram, params("quick", 0, 3)).unwrap();
    assert_eq!(result.series()["origin"], expected_origin);
    assert_eq!(result.series()["anchor_down"], expected_anchor_down);
    assert_eq!(result.series()["anchor_same"], expected_anchor_same);
    assert_eq!(result.series()["fallback"], expected_fallback);
}

#[test]
fn zero_delta_origin_causes_no_modifier_effect() {
    let diagram = load(
        r#"{
          "version": 1,
          "nodes": [
            { "id": "idle", "type": "pool", "resources": { "default": 0 } },
            { "id": "target", "type": "pool", "showInChart": true, "resources": { "default": 5 } }
          ],
          "connections": [
            { "id": "mod", "kind": "state", "originId": "idle", "targetId": "target", "label": "+3" }
          ]
        }"#,
    )
    .unwrap();

    let result = run(&diagram, params("quick", 0, 3)).unwrap();
    assert_eq!(result.series()["target"], vec![5, 5, 5, 5]);
}

#[test]
fn negative_label_rate_moves_zero_then_recovers_signed_state() {
    let diagram = load(
        r#"{
          "version": 1,
          "nodes": [
            { "id": "gate_src", "type": "source", "activationMode": "automatic" },
            { "id": "gate", "type": "pool", "showInChart": true, "resources": { "default": 0 } },
            { "id": "ctrl_src", "type": "source", "activationMode": "automatic" },
            { "id": "ctrl", "type": "pool", "showInChart": true, "resources": { "default": 2 } },
            { "id": "ctrl_drain", "type": "drain", "activationMode": "automatic" },
            { "id": "src", "type": "source", "activationMode": "automatic" },
            { "id": "p", "type": "pool", "showInChart": true, "resources": { "default": 0 } }
          ],
          "connections": [
            { "id": "fill_gate", "kind": "resource", "originId": "gate_src", "targetId": "gate", "label": "1" },
            { "id": "activate_ctrl_src", "kind": "state", "originId": "gate", "targetId": "ctrl_src", "label": ">=1" },
            { "id": "activate_ctrl_drain", "kind": "state", "originId": "gate", "targetId": "ctrl_drain", "label": "<=0" },
            { "id": "fill_ctrl", "kind": "resource", "originId": "ctrl_src", "targetId": "ctrl", "label": "3" },
            { "id": "empty_ctrl", "kind": "resource", "originId": "ctrl", "targetId": "ctrl_drain", "label": "all" },
            { "id": "grow", "kind": "resource", "originId": "src", "targetId": "p", "label": "1" },
            { "id": "mod_grow", "kind": "state", "originId": "ctrl", "targetId": "grow", "label": "+1" }
          ]
        }"#,
    )
    .unwrap();

    let result = run(&diagram, params("quick", 0, 4)).unwrap();
    assert_eq!(result.series()["ctrl"], vec![2, 0, 3, 6, 9]);
    assert_eq!(
        result.series()["p"],
        vec![0, 1, 1, 3, 8],
        "step 2 uses clamped zero from a negative signed rate, then later steps recover"
    );
}

#[test]
fn end_conditions_observe_post_modifier_recorded_value() {
    let diagram = load(
        r#"{
          "version": 1,
          "nodes": [
            { "id": "src", "type": "source", "activationMode": "automatic" },
            { "id": "origin", "type": "pool", "resources": { "default": 0 } },
            { "id": "target", "type": "pool", "showInChart": true, "resources": { "default": 0 } },
            { "id": "done", "type": "endCondition" }
          ],
          "connections": [
            { "id": "fill", "kind": "resource", "originId": "src", "targetId": "origin", "label": "1" },
            { "id": "mod_target", "kind": "state", "originId": "origin", "targetId": "target", "label": "+2" },
            { "id": "stop", "kind": "state", "originId": "target", "targetId": "done", "label": ">=2" }
          ]
        }"#,
    )
    .unwrap();

    let result = run(&diagram, params("quick", 0, 5)).unwrap();
    assert_eq!(result.series()["target"], vec![0, 2]);
    assert_eq!(result.end_condition_id(), Some("done"));
}

#[test]
fn multiple_modifiers_sum_deterministically_at_public_run_surface() {
    let diagram = load(
        r#"{
          "version": 1,
          "nodes": [
            { "id": "src", "type": "source", "activationMode": "automatic" },
            { "id": "origin", "type": "pool", "showInChart": true, "resources": { "default": 0 } },
            { "id": "target", "type": "pool", "showInChart": true, "resources": { "default": 0 } },
            { "id": "out", "type": "pool", "showInChart": true, "resources": { "default": 0 } }
          ],
          "connections": [
            { "id": "feed_origin", "kind": "resource", "originId": "src", "targetId": "origin", "label": "1" },
            { "id": "feed_out", "kind": "resource", "originId": "src", "targetId": "out", "label": "1" },
            { "id": "z_node_plus_two", "kind": "state", "originId": "origin", "targetId": "target", "label": "+2" },
            { "id": "a_node_minus_one", "kind": "state", "originId": "origin", "targetId": "target", "label": "-1" },
            { "id": "z_label_plus_two", "kind": "state", "originId": "origin", "targetId": "feed_out", "label": "+2" },
            { "id": "a_label_minus_one", "kind": "state", "originId": "origin", "targetId": "feed_out", "label": "-1" }
          ]
        }"#,
    )
    .unwrap();

    let result = run(&diagram, params("quick", 0, 3)).unwrap();
    assert_eq!(result.series()["origin"], vec![0, 1, 2, 3]);
    assert_eq!(
        result.series()["target"],
        vec![0, 1, 2, 3],
        "node modifiers sum to +1 per origin delta despite reversed ids"
    );
    assert_eq!(
        result.series()["out"],
        vec![0, 1, 3, 6],
        "label modifiers sum to +1, affecting the next step's resource rate"
    );
}

#[test]
fn node_modifier_public_run_bypasses_target_capacity() {
    let positive = load(
        r#"{
          "version": 1,
          "nodes": [
            { "id": "src", "type": "source", "activationMode": "automatic" },
            { "id": "origin", "type": "pool", "resources": { "default": 0 } },
            { "id": "target", "type": "pool", "showInChart": true, "resources": { "default": 0 }, "capacity": 1 }
          ],
          "connections": [
            { "id": "feed_origin", "kind": "resource", "originId": "src", "targetId": "origin", "label": "1" },
            { "id": "mod_target", "kind": "state", "originId": "origin", "targetId": "target", "label": "+3" }
          ]
        }"#,
    )
    .unwrap();

    let result = run(&positive, params("quick", 0, 1)).unwrap();
    assert_eq!(result.series()["target"], vec![0, 3]);

    let negative = load(
        r#"{
          "version": 1,
          "nodes": [
            { "id": "src", "type": "source", "activationMode": "automatic" },
            { "id": "origin", "type": "pool", "resources": { "default": 0 } },
            { "id": "target", "type": "pool", "showInChart": true, "resources": { "default": 1 }, "capacity": 1 }
          ],
          "connections": [
            { "id": "feed_origin", "kind": "resource", "originId": "src", "targetId": "origin", "label": "1" },
            { "id": "mod_target", "kind": "state", "originId": "origin", "targetId": "target", "label": "-3" }
          ]
        }"#,
    )
    .unwrap();

    let result = run(&negative, params("quick", 0, 1)).unwrap();
    assert_eq!(result.series()["target"], vec![1, 0]);
}

#[test]
fn bathtub_output_is_identical_for_any_seed() {
    let diagram = load(BATHTUB_GROWTH).unwrap();
    let a = run(&diagram, params("quick", 0, 5)).unwrap();
    let b = run(&diagram, params("quick", 999_999, 5)).unwrap();
    assert_eq!(a, b);
}

#[test]
fn series_has_steps_plus_one_entries() {
    let diagram = load(TAP_AND_BUCKET).unwrap();
    for steps in [0u64, 1, 3, 10] {
        let result = run(&diagram, params("quick", 0, steps)).unwrap();
        assert_eq!(
            result.series()["pool"].len() as u64,
            steps + 1,
            "series for {steps} steps must have steps+1 entries"
        );
    }
}

#[test]
fn steps_zero_records_only_the_baseline() {
    let diagram = load(TAP_AND_BUCKET).unwrap();
    let result = run(&diagram, params("quick", 0, 0)).unwrap();
    assert_eq!(result.series()["pool"], vec![0]);
}

#[test]
fn output_is_identical_for_any_seed() {
    // Fixed-rate diagrams never draw from the PRNG, so their output is
    // seed-independent.
    let diagram = load(TAP_AND_BUCKET).unwrap();
    let a = run(&diagram, params("quick", 0, 5)).unwrap();
    let b = run(&diagram, params("quick", 999_999, 5)).unwrap();
    let c = run(&diagram, params("quick", u64::MAX, 5)).unwrap();
    assert_eq!(a, b);
    assert_eq!(a, c);
}

#[test]
fn non_quick_mode_is_rejected() {
    let diagram = load(TAP_AND_BUCKET).unwrap();
    let err = run(&diagram, params("animated", 0, 5)).unwrap_err();
    match err {
        EngineError::Validation(v) => {
            assert!(v.iter().any(|m| m.contains("quick")), "got: {v:?}");
        }
        other => panic!("expected Validation error, got: {other}"),
    }
}

#[test]
fn non_zero_initial_and_non_unit_rate_follow_the_rule() {
    // Pool starts at 2, rate 3, 4 steps -> [2, 5, 8, 11, 14]. Implements the
    // rule, not the golden array.
    let diagram = load(
        r#"{
          "version": 1,
          "nodes": [
            { "id": "src", "type": "source", "activationMode": "automatic" },
            { "id": "pool", "type": "pool", "showInChart": true, "resources": { "default": 2 } }
          ],
          "connections": [
            { "id": "c1", "kind": "resource", "originId": "src", "targetId": "pool", "label": "3" }
          ]
        }"#,
    )
    .unwrap();
    let result = run(&diagram, params("quick", 0, 4)).unwrap();
    assert_eq!(result.series()["pool"], vec![2, 5, 8, 11, 14]);
}

#[test]
fn rate_zero_keeps_the_pool_flat() {
    let diagram = load(
        r#"{
          "version": 1,
          "nodes": [
            { "id": "src", "type": "source", "activationMode": "automatic" },
            { "id": "pool", "type": "pool", "showInChart": true, "resources": { "default": 7 } }
          ],
          "connections": [
            { "id": "c1", "kind": "resource", "originId": "src", "targetId": "pool", "label": "0" }
          ]
        }"#,
    )
    .unwrap();
    let result = run(&diagram, params("quick", 0, 3)).unwrap();
    assert_eq!(result.series()["pool"], vec![7, 7, 7, 7]);
}

#[test]
fn result_serializes_to_the_contract_output() {
    // Full pipeline output matches the frozen adapter stdout shape.
    let diagram = load(TAP_AND_BUCKET).unwrap();
    let result = run(&diagram, params("quick", 0, 5)).unwrap();
    assert_eq!(
        serde_json::to_string(&result).unwrap(),
        r#"{"series":{"pool":[0,1,2,3,4,5]}}"#
    );
}

#[test]
fn two_sources_into_one_pool_accumulate_net_inbound() {
    // Two automatic sources feed one pool (rates 1 and 2): the pool gains the
    // net inbound 3 each step.
    let diagram = load(
        r#"{
          "version": 1,
          "nodes": [
            { "id": "s1", "type": "source", "activationMode": "automatic" },
            { "id": "s2", "type": "source", "activationMode": "automatic" },
            { "id": "pool", "type": "pool", "showInChart": true, "resources": { "default": 0 } }
          ],
          "connections": [
            { "id": "c1", "kind": "resource", "originId": "s1", "targetId": "pool", "label": "1" },
            { "id": "c2", "kind": "resource", "originId": "s2", "targetId": "pool", "label": "2" }
          ]
        }"#,
    )
    .unwrap();
    let result = run(&diagram, params("quick", 0, 3)).unwrap();
    assert_eq!(result.series()["pool"], vec![0, 3, 6, 9]);
}

#[test]
fn two_charted_pools_grow_independently() {
    let diagram = load(
        r#"{
          "version": 1,
          "nodes": [
            { "id": "s1", "type": "source", "activationMode": "automatic" },
            { "id": "s2", "type": "source", "activationMode": "automatic" },
            { "id": "a", "type": "pool", "showInChart": true, "resources": { "default": 0 } },
            { "id": "b", "type": "pool", "showInChart": true, "resources": { "default": 10 } }
          ],
          "connections": [
            { "id": "c1", "kind": "resource", "originId": "s1", "targetId": "a", "label": "1" },
            { "id": "c2", "kind": "resource", "originId": "s2", "targetId": "b", "label": "5" }
          ]
        }"#,
    )
    .unwrap();
    let result = run(&diagram, params("quick", 0, 2)).unwrap();
    assert_eq!(result.series().len(), 2);
    assert_eq!(result.series()["a"], vec![0, 1, 2]);
    assert_eq!(result.series()["b"], vec![10, 15, 20]);
}

#[test]
fn uncharted_pool_is_not_recorded() {
    // A pool without showInChart still accumulates but is not in the series.
    let diagram = load(
        r#"{
          "version": 1,
          "nodes": [
            { "id": "src", "type": "source", "activationMode": "automatic" },
            { "id": "pool", "type": "pool", "resources": { "default": 0 } }
          ],
          "connections": [
            { "id": "c1", "kind": "resource", "originId": "src", "targetId": "pool", "label": "1" }
          ]
        }"#,
    )
    .unwrap();
    let result = run(&diagram, params("quick", 0, 5)).unwrap();
    assert!(
        result.series().is_empty(),
        "no charted nodes -> empty series"
    );
}

#[test]
fn run_params_deserialize_from_the_contract_run_block() {
    let params: RunParams =
        serde_json::from_str(r#"{ "mode": "quick", "seed": 0, "steps": 5 }"#).unwrap();
    assert_eq!(params.mode, "quick");
    assert_eq!(params.seed, 0);
    assert_eq!(params.steps, 5);
}

#[test]
fn run_params_rejects_unknown_field() {
    let r: Result<RunParams, _> =
        serde_json::from_str(r#"{ "mode": "quick", "seed": 0, "steps": 5, "extra": true }"#);
    assert!(
        r.is_err(),
        "deny_unknown_fields should reject the extra key"
    );
}

#[test]
fn multiple_run_fixed_rate_matrix_stats_and_reproducibility_are_pinned() {
    let diagram = load(
        r#"{
          "version": 1,
          "nodes": [
            { "id": "src", "type": "source", "activationMode": "automatic" },
            { "id": "pool", "type": "pool", "showInChart": true, "resources": { "default": 0 } }
          ],
          "connections": [
            { "id": "fill", "kind": "resource", "originId": "src", "targetId": "pool", "label": "2" }
          ]
        }"#,
    )
    .unwrap();

    let batch = run_multiple(&diagram, multi_params(0, 3, 4)).unwrap();
    assert_eq!(batch.iterations(), 4);
    assert_eq!(
        batch.matrix()["pool"],
        vec![
            vec![0, 2, 4, 6],
            vec![0, 2, 4, 6],
            vec![0, 2, 4, 6],
            vec![0, 2, 4, 6],
        ]
    );

    for (step, expected) in [0, 2, 4, 6].into_iter().enumerate() {
        let stats = &batch.stats()["pool"][step];
        assert_eq!(stats.min, expected);
        assert_eq!(stats.max, expected);
        assert_eq!(stats.sum, expected * 4);
        assert_eq!(stats.mean, expected as f64);
        assert_eq!(stats.median, expected as f64);
        assert_eq!(stats.std, 0.0);
    }

    assert_eq!(
        batch,
        run_multiple(&diagram, multi_params(0, 3, 4)).unwrap()
    );
    assert_eq!(
        batch.matrix(),
        run_multiple(&diagram, multi_params(u64::MAX, 3, 4))
            .unwrap()
            .matrix(),
        "fixed-rate batches are independent of the base seed"
    );
}

#[test]
fn multiple_run_seed_derivation_matches_contract_vector() {
    let mut rng = sim_engine::rng::SeededRng::new(0);
    let seeds: Vec<u64> = (0..4).map(|_| rng.next_u64()).collect();
    assert_eq!(
        seeds,
        vec![
            0xe220_a839_7b1d_cdaf,
            0x6e78_9e6a_a1b9_65f4,
            0x06c4_5d18_8009_454f,
            0xf88b_b8a8_724c_81ec,
        ]
    );
}

#[test]
fn multiple_run_d6_matrix_matches_derived_single_runs_and_widens() {
    const FIXTURE: &str = include_str!("../../sim-spec/fixtures/monte-carlo-d6-source.json");
    let fixture: serde_json::Value = serde_json::from_str(FIXTURE).unwrap();
    let diagram = load_value(fixture["diagram"].clone()).unwrap();
    let batch = run_multiple(&diagram, multi_params(0, 4, 4)).unwrap();

    let expected_matrix = vec![
        vec![0, 4, 7, 13, 14],
        vec![0, 3, 4, 7, 10],
        vec![0, 3, 8, 10, 16],
        vec![0, 5, 9, 11, 15],
    ];
    assert_eq!(batch.matrix()["pool"], expected_matrix);

    let seeds = [
        0xe220_a839_7b1d_cdaf,
        0x6e78_9e6a_a1b9_65f4,
        0x06c4_5d18_8009_454f,
        0xf88b_b8a8_724c_81ec,
    ];
    let single_rows: Vec<Vec<i64>> = seeds
        .into_iter()
        .map(|seed| run(&diagram, params("quick", seed, 4)).unwrap().series()["pool"].clone())
        .collect();
    assert_eq!(batch.matrix()["pool"], single_rows);

    let stats = &batch.stats()["pool"];
    assert_eq!(stats[0].std, 0.0);
    assert!(
        stats[4].std > stats[1].std,
        "final sampled distribution should be wider than the first step"
    );
    assert_eq!(stats[4].min, 10);
    assert_eq!(stats[4].max, 16);
    assert_eq!(stats[4].sum, 55);
}

#[test]
fn multiple_run_with_activators_is_reproducible() {
    const FIXTURE: &str = include_str!("../../sim-spec/fixtures/activator-source-threshold.json");
    let fixture: serde_json::Value = serde_json::from_str(FIXTURE).unwrap();
    let diagram = load_value(fixture["diagram"].clone()).unwrap();

    let batch = run_multiple(&diagram, multi_params(0, 8, 3)).unwrap();
    assert_eq!(
        batch.matrix()["gauge"],
        vec![
            vec![0, 1, 2, 3, 4, 5, 6, 7, 8],
            vec![0, 1, 2, 3, 4, 5, 6, 7, 8],
            vec![0, 1, 2, 3, 4, 5, 6, 7, 8],
        ]
    );
    assert_eq!(
        batch.matrix()["out"],
        vec![
            vec![0, 0, 0, 0, 0, 1, 2, 3, 4],
            vec![0, 0, 0, 0, 0, 1, 2, 3, 4],
            vec![0, 0, 0, 0, 0, 1, 2, 3, 4],
        ]
    );
    assert_eq!(
        batch,
        run_multiple(&diagram, multi_params(0, 8, 3)).unwrap()
    );
}

#[test]
fn multiple_run_with_modifiers_is_reproducible() {
    const FIXTURE: &str = include_str!("../../sim-spec/fixtures/engine-of-growth.json");
    let fixture: serde_json::Value = serde_json::from_str(FIXTURE).unwrap();
    let diagram = load_value(fixture["diagram"].clone()).unwrap();

    let batch = run_multiple(&diagram, multi_params(0, 4, 3)).unwrap();
    assert_eq!(
        batch.matrix()["p"],
        vec![
            vec![0, 1, 3, 7, 15],
            vec![0, 1, 3, 7, 15],
            vec![0, 1, 3, 7, 15],
        ]
    );
    assert_eq!(
        batch,
        run_multiple(&diagram, multi_params(0, 4, 3)).unwrap()
    );
    assert_eq!(
        batch.matrix(),
        run_multiple(&diagram, multi_params(u64::MAX, 4, 3))
            .unwrap()
            .matrix(),
        "fixed-rate modifier batches are independent of the base seed"
    );
}

#[test]
fn multiple_run_with_dice_and_modifiers_matches_derived_single_runs() {
    let diagram = load(
        r#"{
          "version": 1,
          "nodes": [
            { "id": "src", "type": "source", "activationMode": "automatic" },
            { "id": "origin", "type": "pool", "showInChart": true, "resources": { "default": 0 } },
            { "id": "target", "type": "pool", "showInChart": true, "resources": { "default": 0 } }
          ],
          "connections": [
            { "id": "roll", "kind": "resource", "originId": "src", "targetId": "origin", "label": "D6" },
            { "id": "copy_delta", "kind": "state", "originId": "origin", "targetId": "target", "label": "+1" }
          ]
        }"#,
    )
    .unwrap();

    let batch = run_multiple(&diagram, multi_params(0, 4, 3)).unwrap();
    let seeds = [
        0xe220_a839_7b1d_cdaf,
        0x6e78_9e6a_a1b9_65f4,
        0x06c4_5d18_8009_454f,
    ];
    let single_rows: Vec<Vec<i64>> = seeds
        .into_iter()
        .map(|seed| run(&diagram, params("quick", seed, 4)).unwrap().series()["target"].clone())
        .collect();

    assert_eq!(
        batch.matrix()["target"],
        single_rows,
        "modifier batch rows must be ordinary quick runs for the derived seeds"
    );
    assert_ne!(
        batch.matrix()["target"][0],
        batch.matrix()["target"][1],
        "dice-bearing modifier rows should prove derived seeds are actually used"
    );
    assert_eq!(
        batch.matrix()["origin"],
        batch.matrix()["target"],
        "the node modifier copies each rolled origin delta into the target"
    );
}

#[test]
fn multiple_run_rejects_zero_iterations() {
    let diagram = load(TAP_AND_BUCKET).unwrap();
    let err = run_multiple(&diagram, multi_params(0, 3, 0)).unwrap_err();
    match err {
        EngineError::Validation(v) => {
            assert!(v.iter().any(|m| m.contains("iterations")), "got: {v:?}");
        }
        other => panic!("expected Validation error, got: {other}"),
    }
}

#[test]
fn multiple_run_rejects_end_conditions() {
    let diagram = load(WIN_LOSE_RACE_END_CONDITION).unwrap();
    let err = run_multiple(&diagram, multi_params(0, 3, 2)).unwrap_err();
    match err {
        EngineError::Validation(v) => {
            assert!(v.iter().any(|m| m.contains("endCondition")), "got: {v:?}");
        }
        other => panic!("expected Validation error, got: {other}"),
    }
}

#[test]
fn multi_run_params_deserialize_as_closed_object() {
    let params: MultiRunParams =
        serde_json::from_str(r#"{ "seed": 0, "steps": 3, "iterations": 4 }"#).unwrap();
    assert_eq!(params.seed, 0);
    assert_eq!(params.steps, 3);
    assert_eq!(params.iterations, 4);

    let r: Result<MultiRunParams, _> =
        serde_json::from_str(r#"{ "seed": 0, "steps": 3, "iterations": 4, "extra": true }"#);
    assert!(
        r.is_err(),
        "deny_unknown_fields should reject the extra key"
    );
}
