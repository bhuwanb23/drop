#![allow(clippy::unwrap_used, clippy::panic, clippy::expect_used)]
//! Sub-phase 3.7 VERIFY loop tests (T17/T18): forced partial
//! completion at the VERIFY turn limit and the full
//! ORIENT->PLAN->EXECUTE->VERIFY end-to-end path. T1/T8-T13/T16
//! live in verify_tests.rs.

mod common;

use common::orient_harness::{
    node_json, orient_text, plan_tail, setup, setup_execute, structured_action, text_action,
    tool_action, Harness,
};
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

fn tc_action(summary: &str) -> MockAction {
    tool_action("task_complete", json!({"summary": summary}))
}

const ALPHA_OLD: &str = "pub fn alpha() -> i32 { 1 }";
const ALPHA_NEW: &str = "pub fn alpha() -> i32 {\n    // 3.7 tuned behavior\n    1\n}";

fn evidence_json(h: &Harness) -> Value {
    let text: Option<String> = h
        .conn
        .query_row(
            "SELECT completion_evidence FROM task_plans WHERE completion_evidence IS NOT NULL ORDER BY rowid DESC LIMIT 1",
            [],
            |row| row.get(0),
        )
        .unwrap();
    let text = text.expect("completion_evidence written");
    serde_json::from_str(&text).unwrap()
}

fn session_status(h: &Harness) -> (String, i64, i64, i64) {
    h.conn
        .query_row(
            "SELECT status, coalesce(completed_at, 0), total_turns, tokens_used FROM sessions LIMIT 1",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .unwrap()
}

const FIVE_FN_FILES: &[(&str, &str)] = &[
    (
        "Cargo.toml",
        "[package]\nname = \"fixture\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    ),
    (
        "src/lib.rs",
        "pub fn f1() -> i32 { 1 }\npub fn f2() -> i32 { 2 }\npub fn f3() -> i32 { 3 }\n\
         pub fn f4() -> i32 { 4 }\npub fn f5() -> i32 { 5 }\n\n\
         #[cfg(test)]\nmod tests {\n    \
         #[test]\n    fn f1_is_one() { assert_eq!(super::f1(), 1); }\n    \
         #[test]\n    fn f2_is_two() { assert_eq!(super::f2(), 2); }\n    \
         #[test]\n    fn f3_is_three() { assert_eq!(super::f3(), 3); }\n    \
         #[test]\n    fn f4_is_four() { assert_eq!(super::f4(), 4); }\n    \
         #[test]\n    fn f5_is_five() { assert_eq!(super::f5(), 5); }\n}\n",
    ),
];

/// T17 — forced partial completion: 4 of 5 nodes done when the
/// EXECUTE limit pushes into VERIFY; VERIFY text turns burn its
/// limit; fraction >= 0.75 with clean latest tests yields
/// PartialComplete, session COMPLETED, evidence verdict
/// PARTIAL_COMPLETE with blocking reasons.
#[tokio::test]
async fn t17_forced_partial_completion() {
    let mut h = setup_execute("v17", "tune five helpers", FIVE_FN_FILES, 13, 10).await;
    h.state.phase_limits.verify_max = 2;
    let qualified: Vec<String> = {
        let conn = h.fx.services.conn.lock().unwrap();
        (1..=5)
            .map(|i| common::tool_fixture::first_entity(&conn, &format!("f{i}")))
            .collect()
    };
    let test_names: Vec<String> = [
        "f1_is_one".to_string(),
        "f2_is_two".to_string(),
        "f3_is_three".to_string(),
        "f4_is_four".to_string(),
        "f5_is_five".to_string(),
    ]
    .to_vec();
    let nodes: Vec<Value> = (0..5usize)
        .map(|idx| {
            node_json(
                u32::try_from(idx).unwrap(),
                &format!("f{}", idx + 1),
                &qualified[idx],
                "src/lib.rs",
                "Tune this helper behavior for the requested change carefully now.",
                vec![test_names[idx].clone()],
            )
        })
        .collect();
    let edges: Vec<Value> = (1..5usize)
        .map(|idx| {
            json!({
                "from_node": idx,
                "to_node": idx - 1,
                "edge_type": "DependsOn",
                "reason": "sequential helper chain"
            })
        })
        .collect();
    let plan = plan_json(
        nodes,
        Value::Array(edges),
        json!([[0], [1], [2], [3], [4]]),
        json!([0, 1, 2, 3, 4]),
    );
    let found: Vec<&str> = qualified.iter().map(String::as_str).collect();
    let found_tests: Vec<&str> = test_names.iter().map(String::as_str).collect();
    let mut actions = vec![
        text_action(&orient_text(&found, &found_tests, "Simple")),
        structured_action(&plan),
    ];
    for i in 1..=4 {
        actions.push(edit_action(
            "src/lib.rs",
            &format!("pub fn f{i}() -> i32 {{ {i} }}"),
            &format!("pub fn f{i}() -> i32 {{\n    // 3.7 tuned f{i}\n    {i}\n}}"),
        ));
        actions.push(run_action(&[&test_names[i - 1]]));
    }
    // Filler EXECUTE text turns until the limit forces VERIFY,
    // then VERIFY text turns until its limit forces assessment.
    for _ in 0..16 {
        actions.push(text_action("working"));
    }
    actions.extend(plan_tail());
    h.script(actions).await;
    let result = h.run().await;
    assert_eq!(result, LoopResult::PartialComplete);
    assert_eq!(h.state.execute_state.completed_count(), 4);
    let (status, completed_at, _turns, _tokens) = session_status(&h);
    assert_eq!(status, "COMPLETED");
    assert!(completed_at > 0);
    let ev = evidence_json(&h);
    assert_eq!(ev["verdict"], "PARTIAL_COMPLETE", "{ev}");
    let blocking: Vec<&str> = ev["blocking_reasons"]
        .as_array()
        .expect("blocking_reasons")
        .iter()
        .filter_map(Value::as_str)
        .collect();
    assert!(blocking.contains(&"ALL_NODES_COMPLETE"), "{ev}");
    assert!(
        blocking
            .iter()
            .any(|b| b.starts_with("Node not completed:")),
        "{ev}"
    );
    h.cleanup();
}

/// T18 — end-to-end: ORIENT -> PLAN -> EXECUTE (two nodes) ->
/// VERIFY (full suite + task_complete) completes the session
/// with evidence and on-disk edits.
#[tokio::test]
async fn t18_end_to_end_completion() {
    let mut h = setup("v18", "tune alpha and beta helpers", None).await;
    h.state.phase_limits.verify_max = 5;
    let (alpha, alpha_test) = h.names("alpha");
    let beta = {
        let conn = h.fx.services.conn.lock().unwrap();
        common::tool_fixture::first_entity(&conn, "beta")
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
        json!([{"from_node": 1, "to_node": 0, "edge_type": "DependsOn", "reason": "beta calls alpha first"}]),
        json!([[0], [1]]),
        json!([0, 1]),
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
            "pub fn beta() -> i32 {\n    // 3.7 tuned beta\n    2\n}",
        ),
        text_action("beta done"),
        run_action(&[]),
        tc_action("alpha and beta tuned"),
    ];
    actions.extend(plan_tail());
    h.script(actions).await;
    let result = h.run().await;
    assert_eq!(result, LoopResult::TaskComplete);
    let (status, _c, _t, _tok) = session_status(&h);
    assert_eq!(status, "COMPLETED");
    let ev = evidence_json(&h);
    assert_eq!(ev["verdict"], "COMPLETE", "{ev}");
    let source = std::fs::read_to_string(h.fx.dir.join("src/lib.rs")).unwrap();
    assert!(source.contains("3.7 tuned behavior"), "{source}");
    assert!(source.contains("3.7 tuned beta"), "{source}");
    h.cleanup();
}
