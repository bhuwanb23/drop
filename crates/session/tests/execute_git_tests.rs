#![allow(clippy::unwrap_used, clippy::panic, clippy::expect_used)]
//! Sub-phase 3.6 EXECUTE git-integration tests T17/T18 (split from
//! execute_more_tests.rs to hold the 400-line limit): git_commit
//! hash accumulation on a git2 fixture repo, and a full
//! ORIENT->PLAN->EXECUTE->VERIFY run leaving a workdir diff.

mod common;

use common::orient_harness::{
    node_json, orient_text, plan_tail, setup, structured_action, text_action, tool_action,
};
use common::tool_fixture::first_entity;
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
const BETA_OLD: &str = "pub fn beta() -> i32 { 2 }";
const BETA_NEW: &str = "pub fn beta() -> i32 {\n    // 3.6 tuned beta\n    2\n}";

fn init_repo(dir: &std::path::Path) -> git2::Repository {
    let repo = git2::Repository::init(dir).unwrap();
    {
        let mut config = repo.config().unwrap();
        config.set_str("user.name", "Tester").unwrap();
        config.set_str("user.email", "t@drop.test").unwrap();
    }
    let mut index = repo.index().unwrap();
    index.add_path(std::path::Path::new("src/lib.rs")).unwrap();
    index
        .add_path(std::path::Path::new("src/greet.rs"))
        .unwrap();
    index.write().unwrap();
    let oid = index.write_tree().unwrap();
    let tree = repo.find_tree(oid).unwrap();
    let signature = repo.signature().unwrap();
    repo.commit(Some("HEAD"), &signature, &signature, "initial", &tree, &[])
        .unwrap();
    drop(tree);
    drop(signature);
    repo
}

/// T17 — git_commit during EXECUTE records the hash in session
/// state, traces GIT_OPERATION_PERFORMED, and lands the edit in HEAD.
#[tokio::test]
async fn t17_git_commit_records_hash() {
    let mut h = setup("e17", "fix the alpha helper", None).await;
    let repo = init_repo(&h.fx.dir);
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
        tool_action("git_commit", json!({"message": "tune alpha"})),
        run_action(&["alpha_is_one"]),
        text_action("committed and green"),
        verify_tail(),
    ];
    actions.extend(plan_tail());
    h.script(actions).await;
    let result = h.run().await;
    assert_eq!(result, LoopResult::TaskComplete);
    assert_eq!(h.state.execute_state.session_commits.len(), 1);
    let git_rows: i64 = h
        .conn
        .query_row(
            "SELECT COUNT(*) FROM action_trace WHERE action_type = 'TOOL_RESULT' \
             AND tool_name = 'git_commit' AND tool_output LIKE '%commit_hash%'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert!(git_rows >= 1, "git_commit TOOL_RESULT row with commit hash");
    let head = repo.head().unwrap().peel_to_commit().unwrap();
    let entry = head
        .tree()
        .unwrap()
        .get_path(std::path::Path::new("src/lib.rs"))
        .unwrap();
    let blob = repo.find_blob(entry.id()).unwrap();
    let content = String::from_utf8_lossy(blob.content());
    assert!(
        content.contains("3.6 tuned"),
        "HEAD contains the edit: {content}"
    );
    h.cleanup();
}

/// T18 — full ORIENT→PLAN→EXECUTE→VERIFY run on a git fixture:
/// edits applied, covering tests pass, workdir diff non-empty.
#[tokio::test]
async fn t18_full_run_git_diff() {
    let mut h = setup("e18", "fix the alpha helper", None).await;
    let repo = init_repo(&h.fx.dir);
    let (alpha, alpha_test) = h.names("alpha");
    let beta = {
        let conn = h.fx.services.conn.lock().unwrap();
        first_entity(&conn, "beta")
    };
    let plan = plan_json(
        vec![alpha_node(&alpha), beta_node(&beta)],
        json!([{"from_node": 1, "to_node": 0, "edge_type": "DependsOn", "reason": "beta calls alpha"}]),
        json!([[0], [1]]),
        json!([0, 1]),
        false,
    );
    let mut actions = vec![
        text_action(&orient_text(&[&alpha], &[&alpha_test], "Simple")),
        structured_action(&plan),
        edit_action("src/lib.rs", ALPHA_OLD, ALPHA_NEW),
        run_action(&["alpha_is_one"]),
        text_action("alpha done"),
        edit_action("src/lib.rs", BETA_OLD, BETA_NEW),
        text_action("beta done"),
        verify_tail(),
    ];
    actions.extend(plan_tail());
    h.script(actions).await;
    let result = h.run().await;
    assert_eq!(result, LoopResult::TaskComplete);
    let source = std::fs::read_to_string(h.fx.dir.join("src/lib.rs")).unwrap();
    assert!(source.contains("3.6 tuned") && source.contains("3.6 tuned beta"));
    let head_tree = repo.head().unwrap().peel_to_tree().unwrap();
    let diff = repo.diff_tree_to_workdir(Some(&head_tree), None).unwrap();
    let mut text = String::new();
    diff.print(git2::DiffFormat::Patch, |_, _, line| {
        text.push_str(&String::from_utf8_lossy(line.content()));
        true
    })
    .unwrap();
    assert!(
        text.contains("3.6 tuned"),
        "workdir diff carries the edits:\n{text}"
    );
    h.cleanup();
}
