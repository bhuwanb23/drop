#![allow(clippy::unwrap_used, clippy::panic, clippy::expect_used)]
//! Sub-phase 3.6 EXECUTE loop tests (T1–T3, T5, T8, T9): scripted
//! ORIENT + PLAN + EXECUTE tool sequences over the indexed fixture
//! with real edit_file/run_tests tools. T4/T6/T10–T12/T14/T17/T18
//! live in execute_more_tests.rs; units in execute_unit_tests.rs.

mod common;

use agent_core::types::NodeId;
use common::orient_harness::{
    node_json, orient_text, plan_tail, setup, structured_action, text_action, tool_action,
};
use common::tool_fixture::first_entity;
use common::MockAction;
use serde_json::{json, Value};
use session::pha::LoopResult;

fn plan_json(nodes: Vec<Value>, edges: Value, groups: Value, topo: Value) -> String {
    json!({
        "nodes": nodes,
        "edges": edges,
        "parallel_groups": groups,
        "topological_order": topo,
        "complexity": "Simple",
        "token_budget": 15000,
        "multi_agent_viable": false,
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
const ALPHA_NEW: &str = "pub fn alpha() -> i32 {\n    // 3.6 tuned behavior\n    1\n}";
const ALPHA_BROKEN: &str = "pub fn alpha() -> i32 { 42 }";

/// T1 — EXECUTE enters, one node edited + tests pass, detector
/// completes it, VERIFY accepts task_complete.
#[tokio::test]
async fn t1_execute_single_node_completes() {
    let mut h = setup("e1", "fix the alpha helper", None).await;
    let (alpha, alpha_test) = h.names("alpha");
    let plan = plan_json(
        vec![alpha_node(&alpha)],
        json!([]),
        json!([[0]]),
        json!([0]),
    );
    let mut actions = vec![
        text_action(&orient_text(&[&alpha], &[&alpha_test], "Simple")),
        structured_action(&plan),
        edit_action("src/lib.rs", ALPHA_OLD, ALPHA_NEW),
        run_action(&["alpha_is_one"]),
        text_action("node done"),
        verify_tail(),
    ];
    actions.extend(plan_tail());
    h.script(actions).await;
    let result = h.run().await;
    assert_eq!(result, LoopResult::TaskComplete);
    assert_eq!(h.trace_count("EXECUTE_TURN_STARTED"), 1);
    assert_eq!(h.trace_count("NODE_COMPLETION_DETECTED"), 1);
    assert!(h
        .state
        .execute_state
        .completed_node_ids
        .contains(&NodeId(0)));
    let payload_text: String = h
        .conn
        .query_row(
            "SELECT payload FROM action_trace WHERE action_type = 'EXECUTE_COMPLETE' LIMIT 1",
            [],
            |row| row.get(0),
        )
        .unwrap();
    let payload: Value = serde_json::from_str(&payload_text).unwrap();
    assert_eq!(payload["nodes_completed"], 1);
    assert_eq!(payload["nodes_total"], 1);
    let source = std::fs::read_to_string(h.fx.dir.join("src/lib.rs")).unwrap();
    assert!(source.contains("3.6 tuned"), "edit applied: {source}");
    h.cleanup();
}

/// T2 — three-node linear progression advances index per node and
/// transitions to VERIFY when all complete.
#[tokio::test]
async fn t2_node_progression_three_nodes() {
    let mut h = setup("e2", "fix the alpha helper", None).await;
    let (alpha, alpha_test) = h.names("alpha");
    let (beta, greet) = {
        let conn = h.fx.services.conn.lock().unwrap();
        (first_entity(&conn, "beta"), first_entity(&conn, "greet"))
    };
    let plan = plan_json(
        vec![
            alpha_node(&alpha),
            node_json(
                1,
                "beta",
                &beta,
                "src/lib.rs",
                "Tune beta behavior for the requested change carefully now.",
                vec![],
            ),
            node_json(
                2,
                "greet",
                &greet,
                "src/greet.rs",
                "Tune greet behavior for the requested change carefully now.",
                vec![],
            ),
        ],
        json!([
            {"from_node": 1, "to_node": 0, "edge_type": "DependsOn", "reason": "beta calls alpha first"},
            {"from_node": 2, "to_node": 1, "edge_type": "DependsOn", "reason": "greet flows through beta first"},
        ]),
        json!([[0], [1], [2]]),
        json!([0, 1, 2]),
    );
    let mut actions = vec![
        text_action(&orient_text(&[&alpha], &[&alpha_test], "Simple")),
        structured_action(&plan),
        edit_action("src/lib.rs", ALPHA_OLD, ALPHA_NEW),
        run_action(&["alpha_is_one"]),
        text_action("alpha done"),
        edit_action(
            "src/lib.rs",
            "pub fn beta() -> i32 { 2 }",
            "pub fn beta() -> i32 {\n    // 3.6 tuned beta\n    2\n}",
        ),
        text_action("beta done"),
        edit_action(
            "src/greet.rs",
            "pub fn greet() -> &'static str {",
            "pub fn greet() -> &'static str {\n    // 3.6 tuned greet",
        ),
        text_action("greet done"),
        verify_tail(),
    ];
    actions.extend(plan_tail());
    h.script(actions).await;
    let result = h.run().await;
    assert_eq!(result, LoopResult::TaskComplete);
    assert_eq!(h.trace_count("NODE_COMPLETION_DETECTED"), 3);
    assert_eq!(h.trace_count("NODE_ADVANCED"), 2);
    assert_eq!(h.state.execute_state.current_node_index, 3);
    assert!(h.state.execute_state.all_nodes_complete);
    assert_eq!(h.state.execute_state.completed_count(), 3);
    h.cleanup();
}

/// T3 — passing tests without an edit do not complete the node;
/// completion fires only after edit + pass (attempts == 2).
#[tokio::test]
async fn t3_completion_requires_edit() {
    let mut h = setup("e3", "fix the alpha helper", None).await;
    let (alpha, alpha_test) = h.names("alpha");
    let plan = plan_json(
        vec![alpha_node(&alpha)],
        json!([]),
        json!([[0]]),
        json!([0]),
    );
    let mut actions = vec![
        text_action(&orient_text(&[&alpha], &[&alpha_test], "Simple")),
        structured_action(&plan),
        run_action(&["alpha_is_one"]),
        text_action("tests pass already"),
        edit_action("src/lib.rs", ALPHA_OLD, ALPHA_NEW),
        run_action(&["alpha_is_one"]),
        text_action("now edited"),
        verify_tail(),
    ];
    actions.extend(plan_tail());
    h.script(actions).await;
    let result = h.run().await;
    assert_eq!(result, LoopResult::TaskComplete);
    assert_eq!(
        h.state.execute_state.node_attempts.get(&NodeId(0)).copied(),
        Some(2)
    );
    assert_eq!(h.trace_count("NODE_COMPLETION_DETECTED"), 1);
    h.cleanup();
}

/// T5 — edit → failing tests → fix → passing tests completes on
/// the second run.
#[tokio::test]
async fn t5_edit_then_test_cycle() {
    let mut h = setup("e5", "fix the alpha helper", None).await;
    let (alpha, alpha_test) = h.names("alpha");
    let plan = plan_json(
        vec![alpha_node(&alpha)],
        json!([]),
        json!([[0]]),
        json!([0]),
    );
    let mut actions = vec![
        text_action(&orient_text(&[&alpha], &[&alpha_test], "Simple")),
        structured_action(&plan),
        edit_action("src/lib.rs", ALPHA_OLD, ALPHA_BROKEN),
        run_action(&["alpha_is_one"]),
        text_action("that broke it"),
        edit_action("src/lib.rs", ALPHA_BROKEN, ALPHA_NEW),
        run_action(&["alpha_is_one"]),
        text_action("fixed"),
        verify_tail(),
    ];
    actions.extend(plan_tail());
    h.script(actions).await;
    let result = h.run().await;
    assert_eq!(result, LoopResult::TaskComplete);
    let stored = h
        .state
        .execute_state
        .last_test_results
        .get(&NodeId(0))
        .expect("stored result");
    assert!(stored.pass_count >= 1 && stored.fail_count == 0);
    assert!(h
        .state
        .execute_state
        .completed_node_ids
        .contains(&NodeId(0)));
    h.cleanup();
}

/// T8 — task_complete with only node 1 of 2 complete is rejected
/// (ALL_NODES_COMPLETE); EXECUTE continues to node 2.
#[tokio::test]
async fn t8_task_complete_dde_rejection() {
    let mut h = setup("e8", "fix the alpha helper", None).await;
    let (alpha, alpha_test) = h.names("alpha");
    let beta = {
        let conn = h.fx.services.conn.lock().unwrap();
        first_entity(&conn, "beta")
    };
    let plan = plan_json(
        vec![
            alpha_node(&alpha),
            node_json(
                1,
                "beta",
                &beta,
                "src/lib.rs",
                "Tune beta behavior for the requested change carefully now.",
                vec![],
            ),
        ],
        json!([
            {"from_node": 1, "to_node": 0, "edge_type": "DependsOn", "reason": "beta depends on alpha first"},
        ]),
        json!([[0], [1]]),
        json!([0, 1]),
    );
    let mut actions = vec![
        text_action(&orient_text(&[&alpha], &[&alpha_test], "Simple")),
        structured_action(&plan),
        edit_action("src/lib.rs", ALPHA_OLD, ALPHA_NEW),
        run_action(&["alpha_is_one"]),
        text_action("alpha done"),
        tool_action("task_complete", json!({"summary": "all done"})),
        text_action("rejected, continuing"),
        edit_action(
            "src/lib.rs",
            "pub fn beta() -> i32 { 2 }",
            "pub fn beta() -> i32 {\n    // 3.6 tuned beta\n    2\n}",
        ),
        text_action("beta done"),
        verify_tail(),
    ];
    actions.extend(plan_tail());
    h.script(actions).await;
    let result = h.run().await;
    assert_eq!(result, LoopResult::TaskComplete);
    let rejection = h
        .state
        .execute_state
        .last_task_complete_rejection
        .clone()
        .expect("rejection recorded");
    assert!(
        rejection.iter().any(|c| c == "ALL_NODES_COMPLETE"),
        "unmet: {rejection:?}"
    );
    assert_eq!(h.state.execute_state.completed_count(), 2);
    h.cleanup();
}

/// T9 — all nodes complete, then task_complete in VERIFY is
/// accepted; EXECUTE completed via the detector (AllNodesComplete).
#[tokio::test]
async fn t9_task_complete_dde_acceptance() {
    let mut h = setup("e9", "fix the alpha helper", None).await;
    let (alpha, alpha_test) = h.names("alpha");
    let plan = plan_json(
        vec![alpha_node(&alpha)],
        json!([]),
        json!([[0]]),
        json!([0]),
    );
    let mut actions = vec![
        text_action(&orient_text(&[&alpha], &[&alpha_test], "Simple")),
        structured_action(&plan),
        edit_action("src/lib.rs", ALPHA_OLD, ALPHA_NEW),
        run_action(&["alpha_is_one"]),
        text_action("node done"),
        verify_tail(),
    ];
    actions.extend(plan_tail());
    h.script(actions).await;
    let result = h.run().await;
    assert_eq!(result, LoopResult::TaskComplete);
    assert!(h.state.verify_state.completion_summary.is_some());
    let payload_text: String = h
        .conn
        .query_row(
            "SELECT payload FROM action_trace WHERE action_type = 'EXECUTE_COMPLETE' LIMIT 1",
            [],
            |row| row.get(0),
        )
        .unwrap();
    let payload: Value = serde_json::from_str(&payload_text).unwrap();
    assert_eq!(payload["transition_reason"], "AllNodesComplete");
    assert_eq!(payload["nodes_completed"], 1);
    h.cleanup();
}
