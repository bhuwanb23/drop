#![allow(clippy::unwrap_used, clippy::panic, clippy::expect_used)]
//! Sub-phase 3.6 EXECUTE tests T4/T6/T10-T12/T14/T17/T18: failing-test
//! guard, edit-failure hint, turn limit, budget-critical transition,
//! checkpoint persistence, parallel-group order. Git tests
//! (T17/T18) live in execute_git_tests.rs.

mod common;

use agent_core::types::NodeId;
use common::orient_harness::{
    node_json, orient_text, plan_tail, setup, setup_execute, structured_action, text_action,
    tool_action,
};
use common::tool_fixture::{first_entity, INDEXED_FILES};
use common::MockAction;
use serde_json::{json, Value};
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

fn beta_node(beta: &str) -> Value {
    node_json(
        1,
        "beta",
        beta,
        "src/lib.rs",
        "Tune beta behavior for the requested change carefully now.",
        vec![],
    )
}

fn greet_node(greet: &str) -> Value {
    node_json(
        2,
        "greet",
        greet,
        "src/greet.rs",
        "Tune greet behavior for the requested change carefully now.",
        vec![],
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
const BETA_OLD: &str = "pub fn beta() -> i32 { 2 }";
const BETA_NEW: &str = "pub fn beta() -> i32 {\n    // 3.6 tuned beta\n    2\n}";
const GREET_OLD: &str = "pub fn greet() -> &'static str {";
const GREET_NEW: &str = "pub fn greet() -> &'static str {\n    // 3.6 tuned greet";

fn payloads(h: &common::orient_harness::Harness, action_type: &str) -> Vec<Value> {
    let mut stmt = h
        .conn
        .prepare(
            "SELECT payload FROM action_trace WHERE action_type = ?1 \
             AND session_id = ?2 ORDER BY rowid",
        )
        .unwrap();
    let rows = stmt
        .query_map(
            rusqlite::params![action_type, h.state.session_id.to_string()],
            |row| row.get::<_, String>(0),
        )
        .unwrap();
    rows.filter_map(Result::ok)
        .filter_map(|text| serde_json::from_str(&text).ok())
        .collect()
}

fn find_u64(value: &Value, key: &str) -> Option<u64> {
    match value {
        Value::Object(map) => {
            if let Some(found) = map.get(key).and_then(Value::as_u64) {
                return Some(found);
            }
            map.values().find_map(|v| find_u64(v, key))
        }
        Value::Array(items) => items.iter().find_map(|v| find_u64(v, key)),
        _ => None,
    }
}

/// T4 — edit applied but covering tests fail: node never completes
/// (5 EXECUTE turns burn out at the config-floor turn limit).
#[tokio::test]
async fn t4_failing_tests_never_complete() {
    let mut h = setup_execute("e4", "fix the alpha helper", &INDEXED_FILES, 5, 3).await;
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
        edit_action("src/lib.rs", ALPHA_OLD, ALPHA_BROKEN),
        run_action(&["alpha_is_one"]),
        text_action("tests still failing"),
        text_action("retrying"),
        text_action("retrying again"),
        text_action("still failing"),
        text_action("giving up"),
        verify_tail(),
    ];
    actions.extend(plan_tail());
    h.script(actions).await;
    let _result = h.run().await;
    assert_eq!(h.state.execute_state.completed_count(), 0);
    assert_eq!(h.trace_count("NODE_COMPLETION_DETECTED"), 0);
    assert_eq!(
        h.state.execute_state.node_attempts.get(&NodeId(0)).copied(),
        Some(5)
    );
    h.cleanup();
}

/// T6 — a failed edit (stale old_text) surfaces as an edit-failure
/// hint line in the next turn's request; a correct retry completes.
#[tokio::test]
async fn t6_edit_failure_hint_next_turn() {
    let mut h = setup("e6", "fix the alpha helper", None).await;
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
        edit_action(
            "src/lib.rs",
            "pub fn alpha() -> i32 {\n    999\n}",
            ALPHA_NEW,
        ),
        text_action("edit refused"),
        edit_action("src/lib.rs", ALPHA_OLD, ALPHA_NEW),
        run_action(&["alpha_is_one"]),
        text_action("fixed now"),
        verify_tail(),
    ];
    actions.extend(plan_tail());
    h.script(actions).await;
    let result = h.run().await;
    assert_eq!(result, LoopResult::TaskComplete);
    assert!(
        h.bodies().contains("Last edit attempt FAILED"),
        "edit-failure hint rendered in a later request"
    );
    assert_eq!(h.state.execute_state.completed_count(), 1);
    h.cleanup();
}

/// T10 — no progress within execute_max_turns (config floor 5)
/// transitions to VERIFY with TurnLimitReached; zero nodes complete.
#[tokio::test]
async fn t10_execute_turn_limit() {
    let mut h = setup_execute("e10", "fix the alpha helper", &INDEXED_FILES, 5, 3).await;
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
    ];
    for _ in 0..6 {
        actions.push(text_action("thinking"));
    }
    actions.push(verify_tail());
    actions.extend(plan_tail());
    h.script(actions).await;
    let _result = h.run().await;
    assert_eq!(h.state.execute_state.completed_count(), 0);
    assert_eq!(h.trace_count("NODE_COMPLETION_DETECTED"), 0);
    let transitions = payloads(&h, "PHASE_TRANSITION");
    assert!(
        transitions
            .iter()
            .any(|p| p.to_string().contains("TurnLimitReached")),
        "TurnLimitReached transition emitted: {transitions:?}"
    );
    h.cleanup();
}

/// T11 — budget crosses into CRITICAL during the first EXECUTE
/// turn: the WARNING note rides that turn's request, Step-8 then
/// transitions EXECUTE->VERIFY with BudgetPressure, and the session
/// is not budget-exhausted.
///
/// Adaptation (verified by probe): a CRITICAL note in an EXECUTE
/// body is unreachable under the loop's Step-8 semantics — when the
/// PLAN turn ends already Critical, Step-8 bounces EXECUTE->VERIFY
/// before any EXECUTE turn runs (no CURRENT NODE body, zero
/// EXECUTE_TURN_STARTED). So entry is WARNING (155/205 = 75%:
/// orient 15 + plan structured 140 pre-consumed) and the turn's own
/// 15 tokens push it to 82% Critical.
#[tokio::test]
async fn t11_budget_critical_transition() {
    let mut h = setup("e11", "fix the alpha helper", None).await;
    h.budget = common::test_budget(205);
    let (alpha, alpha_test) = h.names("alpha");
    let plan = plan_json(
        vec![alpha_node(&alpha)],
        json!([]),
        json!([[0]]),
        json!([0]),
        false,
    );
    let actions = vec![
        text_action(&orient_text(&[&alpha], &[&alpha_test], "Simple")),
        structured_action(&plan),
        text_action("working under pressure"),
        verify_tail(),
        verify_tail(),
        verify_tail(),
    ];
    h.script(actions).await;
    let result = h.run().await;
    assert_eq!(h.trace_count("EXECUTE_TURN_STARTED"), 1);
    assert!(
        h.bodies().contains("Budget WARNING"),
        "warning budget note injected into the EXECUTE request"
    );
    let transitions = payloads(&h, "PHASE_TRANSITION");
    assert!(
        transitions
            .iter()
            .any(|p| p.to_string().contains("BudgetPressure")),
        "BudgetPressure transition emitted: {transitions:?}"
    );
    // Sub-phase 3.10: with graceful round-limit degradation in
    // `run_turn`, VERIFY loops on the rejected `task_complete`
    // (node never edited) until the tiny 205-token budget
    // exhausts. Pre-3.10 this passed only because the
    // round-limit hard error ended the session as `Failed`.
    assert_eq!(format!("{result:?}"), "BudgetExhausted");
    h.cleanup();
}

/// T12 — checkpoint_interval_turns=2 over 6 idle turns writes three
/// checkpoints (turn-end 2/4/6) into task_plans.checkpoint JSON.
#[tokio::test]
async fn t12_checkpoint_interval_persists() {
    let mut h = setup_execute("e12", "fix the alpha helper", &INDEXED_FILES, 15, 2).await;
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
    ];
    for _ in 0..6 {
        actions.push(text_action("idle turn"));
    }
    actions.extend([
        edit_action("src/lib.rs", ALPHA_OLD, ALPHA_NEW),
        run_action(&["alpha_is_one"]),
        text_action("done"),
        verify_tail(),
    ]);
    actions.extend(plan_tail());
    h.script(actions).await;
    let result = h.run().await;
    assert_eq!(result, LoopResult::TaskComplete);
    // 3.8: 3 interval checkpoints (turns 2/4/6) + 3 phase-transition
    // checkpoints (ORIENT->PLAN, PLAN->EXECUTE, EXECUTE->VERIFY).
    // 4.3: TECCS adds its own interval checkpoints during the idle
    // EXECUTE turns (interval_turns=2 flows into TeccsConfig too).
    assert_eq!(h.trace_count("CHECKPOINT"), 9);
    let teccs_rows: i64 = h
        .conn
        .query_row(
            "SELECT COUNT(*) FROM action_trace WHERE action_type = 'CHECKPOINT' \
             AND payload LIKE '%\"trigger_reason\":\"INTERVAL_REACHED\"%'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(
        teccs_rows, 3,
        "TECCS interval checkpoints during idle turns"
    );
    let (count, checkpoint): (i64, String) = h
        .conn
        .query_row(
            "SELECT checkpoint_count, checkpoint FROM task_plans \
             ORDER BY rowid DESC LIMIT 1",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!(count, 3);
    assert!(checkpoint.contains("completed_node_ids"), "{checkpoint}");
    assert!(checkpoint.contains("current_node_index"), "{checkpoint}");
    h.cleanup();
}

/// T14 — parallel groups [[0,1],[2]] execute sequentially in
/// topological order; completions land in node order 0,1,2.
#[tokio::test]
async fn t14_parallel_groups_sequential_order() {
    let mut h = setup("e14", "fix the alpha helper", None).await;
    let (alpha, alpha_test) = h.names("alpha");
    let (beta, greet) = {
        let conn = h.fx.services.conn.lock().unwrap();
        (first_entity(&conn, "beta"), first_entity(&conn, "greet"))
    };
    let plan = plan_json(
        vec![alpha_node(&alpha), beta_node(&beta), greet_node(&greet)],
        json!([{"from_node": 2, "to_node": 1, "edge_type": "DependsOn", "reason": "greet after beta"}]),
        json!([[0, 1], [2]]),
        json!([0, 1, 2]),
        true,
    );
    let mut actions = vec![
        text_action(&orient_text(&[&alpha], &[&alpha_test], "Simple")),
        structured_action(&plan),
        edit_action("src/lib.rs", ALPHA_OLD, ALPHA_NEW),
        run_action(&["alpha_is_one"]),
        text_action("alpha done"),
        edit_action("src/lib.rs", BETA_OLD, BETA_NEW),
        text_action("beta done"),
        edit_action("src/greet.rs", GREET_OLD, GREET_NEW),
        text_action("greet done"),
        verify_tail(),
    ];
    actions.extend(plan_tail());
    h.script(actions).await;
    let result = h.run().await;
    assert_eq!(result, LoopResult::TaskComplete);
    let detections = payloads(&h, "NODE_COMPLETION_DETECTED");
    let order: Vec<u64> = detections
        .iter()
        .filter_map(|p| find_u64(p, "node_id"))
        .collect();
    assert_eq!(order, vec![0, 1, 2], "sequential topo completion order");
    let multi: i64 = h
        .conn
        .query_row(
            "SELECT multi_agent_viable FROM task_plans ORDER BY rowid DESC LIMIT 1",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(multi, 1);
    h.cleanup();
}
