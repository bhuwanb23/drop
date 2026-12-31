#![allow(clippy::unwrap_used, clippy::panic, clippy::expect_used)]
//! Sub-phase 4.1 SIM loop-integration tests (guide T10/T15):
//! a Block verdict skips that turn's model call and injects its
//! instruction into history; with all-pass stubs the turn's
//! SIM_RUN_COMPLETED row precedes its MODEL_CALL_STARTED row.

mod common;

use std::sync::Arc;

use common::orient_harness::{
    node_json, orient_text, plan_tail, setup_execute, structured_action, text_action, tool_action,
};
use common::sim_support::{make_runner, pass_specs, spec};
use common::tool_fixture::INDEXED_FILES;
use common::MockAction;
use serde_json::{json, Value};
use session::pha::sim::types::{CheckResult, FailureLayer};
use session::pha::LoopResult;

fn plan_json(nodes: Vec<Value>, edges: Value, groups: Value, topo: Value, multi: bool) -> String {
    json!({
        "nodes": nodes,
        "edges": edges,
        "parallel_groups": groups,
        "topological_order": topo,
        "complexity": "Simple",
        "token_budget": 15000,
        "multi_agent_viable": multi,
        "estimated_turns": 3
    })
    .to_string()
}

fn alpha_node(alpha: &str) -> Value {
    node_json(
        0,
        "alpha",
        alpha,
        "src/lib.rs",
        "Tune alpha behavior for the requested change carefully now.",
        vec!["alpha_is_one".to_string()],
    )
}

fn edit_action(path: &str, old: &str, new: &str) -> MockAction {
    tool_action(
        "edit_file",
        json!({"path": path, "old_text": old, "new_text": new}),
    )
}

fn run_action(targets: &[&str]) -> MockAction {
    tool_action("run_tests", json!({"targets": targets}))
}

fn verify_tail() -> MockAction {
    tool_action("task_complete", json!({"summary": "execute done"}))
}

const ALPHA_OLD: &str = "pub fn alpha() -> i32 { 1 }";
const ALPHA_NEW: &str = "pub fn alpha() -> i32 {\n    // 4.1 tuned behavior\n    1\n}";

async fn completing_script(h: &common::orient_harness::Harness) -> Vec<MockAction> {
    let (alpha, alpha_test) = h.names("alpha");
    let plan = plan_json(
        vec![alpha_node(&alpha)],
        json!([]),
        json!([[0]]),
        json!([0]),
        false,
    );
    let mut actions = vec![
        text_action(&orient_text(&[&alpha], &[&alpha_test], "Simple")),
        structured_action(&plan),
        edit_action("src/lib.rs", ALPHA_OLD, ALPHA_NEW),
        run_action(&["alpha_is_one"]),
        text_action("fixed now"),
        verify_tail(),
    ];
    actions.extend(plan_tail());
    actions
}

// ---------- T10: Block skips model call, instruction injected ----------

#[tokio::test]
async fn sim_t10_loop_block_injects_instruction() {
    let mut h = setup_execute("sim10", "fix the alpha helper", &INDEXED_FILES, 20, 3).await;
    let actions = completing_script(&h).await;
    let mut specs = pass_specs();
    specs[3] = spec(CheckResult::Block {
        reason: "drift".to_string(),
        instruction: Some("stop and re-read the plan".to_string()),
    });
    specs[3].once = true;
    let (runner, _) = make_runner(Arc::clone(&h.fx.tracer), 100, specs);
    h.params.sim_runner = Arc::new(runner);
    h.script(actions).await;
    let result = h.run().await;
    assert_eq!(result, LoopResult::TaskComplete);
    assert!(
        h.bodies()
            .contains("[SYSTEM NOTE] stop and re-read the plan"),
        "block instruction landed in a later request"
    );
    assert_eq!(h.state.execute_state.completed_count(), 1);
    h.cleanup();
}

// ---------- T15: SIM row precedes that turn's model call ----------

#[tokio::test]
async fn sim_t15_loop_sim_precedes_model_call() {
    let mut h = setup_execute("sim15", "fix the alpha helper", &INDEXED_FILES, 20, 3).await;
    let actions = completing_script(&h).await;
    h.script(actions).await;
    let result = h.run().await;
    assert_eq!(result, LoopResult::TaskComplete);

    let sim_rows = h.trace_count("SIM_RUN_COMPLETED");
    assert!(sim_rows >= 1, "SIM ran on EXECUTE turns: {sim_rows}");

    let first_model_seq: i64 = h
        .conn
        .query_row(
            "SELECT MIN(sequence_number) FROM action_trace \
             WHERE action_type = 'MODEL_CALL_STARTED' AND phase = 'EXECUTE'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    let first_sim_seq: i64 = h
        .conn
        .query_row(
            "SELECT MIN(sequence_number) FROM action_trace \
             WHERE action_type = 'SIM_RUN_COMPLETED'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert!(
        first_sim_seq < first_model_seq,
        "SIM ({first_sim_seq}) precedes first EXECUTE model call ({first_model_seq})"
    );
    h.cleanup();
}

// ---------- T16 (4.2): real FLAE LAYER_1 block in the loop ----------

#[tokio::test]
async fn sim_t16_loop_flae_layer1_blocks_when_stuck() {
    // Small EXECUTE budget: blocked turns burn it until the limit
    // forces VERIFY (documented behavior).
    let mut h = setup_execute("sim16", "fix the alpha helper", &INDEXED_FILES, 6, 3).await;
    // Seed the stuck history FLAE's adapted LAYER_1 rule reads:
    // run_tests failing in 3 distinct turns, no successful edit,
    // and an entering no-progress streak of 3.
    h.state.execute_state.consecutive_no_progress_turns = 3;
    let sid = h.fx.session_id.to_string();
    // The tracer assigns sequence numbers from its own counter
    // starting at 1; seed far above it so the rows sort newest in
    // the prefetch window.
    let mut seq: i64 = 1_000_000;
    // Turns 90..92: above every ORIENT/PLAN global turn so the
    // seeded failures are the latest turn FLAE classifies.
    for turn in 90..=92u32 {
        seq += 1;
        h.conn
            .execute(
                "INSERT INTO action_trace (trace_id, session_id, turn_number, \
                 sequence_number, phase, action_type, tool_name, tool_output, payload, \
                 created_at) \
                 VALUES (?1, ?2, ?3, ?4, 'EXECUTE', 'TOOL_RESULT', 'run_tests', ?5, ?6, \
                 datetime('now'))",
                rusqlite::params![
                    uuid::Uuid::new_v4().to_string(),
                    sid,
                    turn,
                    seq,
                    r#"{"pass_count":0,"fail_count":1,"results":[]}"#,
                    r#"{"success":false}"#,
                ],
            )
            .unwrap();
    }

    let (alpha, alpha_test) = h.names("alpha");
    let plan = plan_json(
        vec![alpha_node(&alpha)],
        json!([]),
        json!([[0]]),
        json!([0]),
        false,
    );
    let mut actions = vec![
        text_action(&orient_text(&[&alpha], &[&alpha_test], "Simple")),
        structured_action(&plan),
        run_action(&["alpha_is_one"]),
        run_action(&["alpha_is_one"]),
        run_action(&["alpha_is_one"]),
        edit_action("src/lib.rs", ALPHA_OLD, ALPHA_NEW),
        run_action(&["alpha_is_one"]),
        text_action("fixed now"),
        verify_tail(),
    ];
    actions.extend(plan_tail());
    h.script(actions).await;
    // Default harness runner = with_stubs → real FLAE at layer 2.
    let _result = h.run().await;

    // The escalation blocked every EXECUTE turn: BlockThisTurn
    // verdicts were recorded and the model was never called during
    // EXECUTE (the loop-level T8 assertion).
    let execute_model_calls: i64 = h
        .conn
        .query_row(
            "SELECT COUNT(*) FROM action_trace \
             WHERE action_type = 'MODEL_CALL_STARTED' AND phase = 'EXECUTE'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(
        execute_model_calls, 0,
        "LAYER_1-blocked turns never reach the model"
    );
    let mut stmt = h
        .conn
        .prepare("SELECT payload FROM action_trace WHERE action_type = 'SIM_RUN_COMPLETED'")
        .unwrap();
    let payloads: Vec<String> = stmt
        .query_map([], |r| r.get::<_, String>(0))
        .unwrap()
        .filter_map(Result::ok)
        .collect();
    assert!(
        payloads.iter().any(|p| p.contains("BlockThisTurn")),
        "a BlockThisTurn verdict row was recorded: {payloads:?}"
    );
    assert_eq!(
        h.state.execute_state.last_attribution,
        Some(FailureLayer::Layer1)
    );
    assert!(h.state.execute_state.consecutive_no_progress_turns >= 4);
    h.cleanup();
}
