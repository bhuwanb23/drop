#![allow(clippy::unwrap_used, clippy::panic, clippy::expect_used)]
//! Sub-phase 3.7 VERIFY loop tests (T1, T8–T13, T16–T18):
//! scripted ORIENT + PLAN + EXECUTE + VERIFY cycles over the
//! indexed fixture with real tools. Units in verify_unit_tests.rs.

mod common;

use agent_core::types::NodeId;
use common::orient_harness::{
    node_json, orient_text, plan_tail, setup, setup_execute, setup_files, structured_action,
    text_action, tool_action, Harness,
};
use common::tool_fixture::INDEXED_FILES;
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

fn single_alpha_plan(alpha: &str) -> String {
    plan_json(vec![alpha_node(alpha)], json!([]), json!([[0]]), json!([0]))
}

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

/// T1 — EXECUTE transitions into VERIFY, emits VERIFY_TURN_STARTED
/// + DDE_CHECK_COMPLETED, and an accepting task_complete ends the
/// run as TaskComplete.
#[tokio::test]
async fn t1_verify_entry_and_accept() {
    let mut h = setup("v1", "fix the alpha helper", None).await;
    let (alpha, alpha_test) = h.names("alpha");
    let mut actions = vec![
        text_action(&orient_text(&[&alpha], &[&alpha_test], "Simple")),
        structured_action(&single_alpha_plan(&alpha)),
        edit_action("src/lib.rs", ALPHA_OLD, ALPHA_NEW),
        run_action(&["alpha_is_one"]),
        text_action("node done"),
        tc_action("execute done"),
    ];
    actions.extend(plan_tail());
    h.script(actions).await;
    let result = h.run().await;
    assert_eq!(result, LoopResult::TaskComplete);
    assert_eq!(h.trace_count("VERIFY_TURN_STARTED"), 1);
    assert_eq!(h.trace_count("DDE_CHECK_COMPLETED"), 1);
    assert_eq!(h.trace_count("TASK_COMPLETE_ACCEPTED"), 1);
    assert_eq!(h.trace_count("TASK_COMPLETE_REJECTED"), 0);
    h.cleanup();
}

/// Happy-path VERIFY script shared by T8/T11/T12/T13: EXECUTE
/// edits + tests, VERIFY runs the full suite + lint, then
/// task_complete with entities_modified.
async fn happy_harness(tag: &str) -> Harness {
    let mut h = setup(tag, "fix the alpha helper", None).await;
    h.state.phase_limits.verify_max = 5;
    let (alpha, alpha_test) = h.names("alpha");
    let mut actions = vec![
        text_action(&orient_text(&[&alpha], &[&alpha_test], "Simple")),
        structured_action(&single_alpha_plan(&alpha)),
        edit_action("src/lib.rs", ALPHA_OLD, ALPHA_NEW),
        run_action(&["alpha_is_one"]),
        text_action("node done"),
        run_action(&[]),
        tool_action("run_command", json!({"command": "cargo clippy"})),
        tool_action(
            "task_complete",
            json!({
                "summary": "alpha tuned and verified",
                "entities_modified": [alpha]
            }),
        ),
    ];
    actions.extend(plan_tail());
    h.script(actions).await;
    let result = h.run().await;
    assert_eq!(result, LoopResult::TaskComplete);
    h
}

/// T8 — VERIFY happy path: full-suite run + lint command pass,
/// task_complete accepted, evidence written and parseable.
#[tokio::test]
async fn t8_verify_happy_path() {
    let h = happy_harness("v8").await;
    assert_eq!(h.trace_count("TASK_COMPLETE_ACCEPTED"), 1);
    let ev = evidence_json(&h);
    assert_eq!(ev["verdict"], "COMPLETE");
    assert_eq!(ev["summary"], "alpha tuned and verified");
    assert_eq!(ev["dde_criteria"]["tests_pass"], "PASS");
    assert_eq!(ev["dde_criteria"]["lint_pass"], "PASS");
    assert_eq!(ev["dde_criteria"]["entity_edited"], "PASS");
    assert_eq!(ev["dde_criteria"]["all_nodes_complete"], "PASS");
    h.cleanup();
}

/// T11 — evidence assembly fields: TIG/VFEP layers NotChecked in
/// Phase 3 MVP, verdict Complete, test layers carry real counts,
/// totals positive.
#[tokio::test]
async fn t11_evidence_fields() {
    let h = happy_harness("v11").await;
    let ev = evidence_json(&h);
    assert_eq!(ev["verdict"], "COMPLETE");
    assert_eq!(
        ev["verification_integrity"]["tig_verdict"], "NOT_CHECKED",
        "{ev}"
    );
    assert_eq!(
        ev["vfep_results"]["l1_syntax_lint"]["status"],
        "NOT_CHECKED"
    );
    assert_eq!(ev["vfep_results"]["l2_existing_tests"]["status"], "PASS");
    assert!(
        ev["vfep_results"]["l2_existing_tests"]["tests_run"]
            .as_u64()
            .unwrap_or(0)
            > 0,
        "{ev}"
    );
    assert!(ev["total_turns"].as_u64().unwrap_or(0) > 0, "{ev}");
    assert!(ev["total_tokens_used"].as_u64().unwrap_or(0) > 0, "{ev}");
    assert!(ev["completed_at"].is_string(), "{ev}");
    h.cleanup();
}

/// T12 — evidence lists the modified file/entity and edit
/// integrity counts real traced edits.
#[tokio::test]
async fn t12_evidence_files_and_edits() {
    let h = happy_harness("v12").await;
    let ev = evidence_json(&h);
    let files: Vec<&str> = ev["files_modified"]
        .as_array()
        .expect("files_modified array")
        .iter()
        .filter_map(Value::as_str)
        .collect();
    assert!(files.iter().any(|f| f.contains("src/lib.rs")), "{ev}");
    assert!(
        ev["entities_modified"]
            .as_array()
            .is_some_and(|a| !a.is_empty()),
        "{ev}"
    );
    assert!(
        ev["edit_integrity"]["successful_edits"]
            .as_u64()
            .unwrap_or(0)
            >= 1,
        "{ev}"
    );
    assert!(
        ev["edit_integrity"]["total_edits"].as_u64().unwrap_or(0) >= 1,
        "{ev}"
    );
    h.cleanup();
}

/// T13 — the sessions row is finalized COMPLETED with
/// completed_at/turns/tokens recorded, exactly once.
#[tokio::test]
async fn t13_session_row_finalized() {
    let h = happy_harness("v13").await;
    let (status, completed_at, turns, tokens) = session_status(&h);
    assert_eq!(status, "COMPLETED");
    assert!(completed_at > 0, "completed_at recorded");
    assert!(turns > 0, "total_turns recorded");
    assert!(tokens > 0, "tokens_used recorded");
    assert_eq!(h.trace_count("TASK_COMPLETE_ACCEPTED"), 1);
    h.cleanup();
}

const TWO_TEST_FILES: &[(&str, &str)] = &[
    (
        "Cargo.toml",
        "[package]\nname = \"fixture\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    ),
    (
        "src/lib.rs",
        "/// Alpha helper docs.\npub fn alpha() -> i32 { 1 }\n\
         pub fn beta() -> i32 { 2 }\n\n\
         #[cfg(test)]\nmod tests {\n    \
         #[test]\n    fn alpha_is_one() { assert_eq!(super::alpha(), 1); }\n    \
         #[test]\n    fn beta_is_two() { assert_eq!(super::beta(), 2); }\n}\n",
    ),
];

/// T9 (+T16 assertions) — VERIFY full-suite failure rejects
/// task_complete naming TESTS_PASS, cycles increments once,
/// re-entry into EXECUTE preserves node progress and carries the
/// rejection into the next EXECUTE request; after the fix the
/// retry is accepted.
#[tokio::test]
async fn t9_rejection_reentry_and_fix() {
    let mut h = setup_files("v9", "fix the alpha helper", None, TWO_TEST_FILES).await;
    h.state.phase_limits.verify_max = 5;
    let (alpha, alpha_test) = h.names("alpha");
    let mut actions = vec![
        text_action(&orient_text(&[&alpha], &[&alpha_test], "Simple")),
        structured_action(&single_alpha_plan(&alpha)),
        edit_action("src/lib.rs", ALPHA_OLD, ALPHA_NEW),
        edit_action(
            "src/lib.rs",
            "pub fn beta() -> i32 { 2 }",
            "pub fn beta() -> i32 { 99 }",
        ),
        run_action(&["alpha_is_one"]),
        text_action("node done"),
        // VERIFY turn: full suite fails on beta_is_two, then the
        // completion attempt is rejected; trailing text ends it.
        run_action(&[]),
        tc_action("looks done"),
        text_action("attempted"),
        // EXECUTE re-entry turn: fix beta and retest.
        edit_action(
            "src/lib.rs",
            "pub fn beta() -> i32 { 99 }",
            "pub fn beta() -> i32 { 2 }",
        ),
        run_action(&[]),
        text_action("fixed"),
        // VERIFY: full suite passes now, completion accepted.
        run_action(&[]),
        tc_action("fixed"),
    ];
    actions.extend(plan_tail());
    h.script(actions).await;
    let result = h.run().await;
    assert_eq!(result, LoopResult::TaskComplete);
    assert_eq!(h.trace_count("TASK_COMPLETE_REJECTED"), 1);
    assert_eq!(h.trace_count("TASK_COMPLETE_ACCEPTED"), 1);
    assert_eq!(h.state.verify_state.cycles, 1);
    // T16: node progress preserved across the rejection bounce.
    assert!(h
        .state
        .execute_state
        .completed_node_ids
        .contains(&NodeId(0)));
    assert_eq!(h.state.execute_state.completed_count(), 1);
    // EXECUTE_TURN_STARTED fires once (first entry); the re-entry
    // turn short-circuits through the completion check.
    assert_eq!(h.trace_count("EXECUTE_TURN_STARTED"), 1);
    // The rejection reaches the re-entered EXECUTE request.
    let bodies = h.bodies();
    assert!(
        bodies.contains("TESTS_PASS"),
        "rejection named in re-entry request"
    );
    let source = std::fs::read_to_string(h.fx.dir.join("src/lib.rs")).unwrap();
    assert!(source.contains("pub fn beta() -> i32 { 2 }"), "{source}");
    h.cleanup();
}

/// T10 — two failed VERIFY cycles plan re-entries; the third
/// rejection does not, and the run halts at the VERIFY turn
/// limit with the session HALTED (too few nodes complete for a
/// forced partial completion).
#[tokio::test]
async fn t10_two_cycles_then_halt() {
    let mut h = setup_execute("v10", "fix the alpha helper", &INDEXED_FILES, 3, 10).await;
    h.state.phase_limits.verify_max = 5;
    let (alpha, alpha_test) = h.names("alpha");
    let greet = {
        let conn = h.fx.services.conn.lock().unwrap();
        common::tool_fixture::first_entity(&conn, "greet")
    };
    let plan = plan_json(
        vec![
            alpha_node(&alpha),
            node_json(
                1,
                "greet",
                &greet,
                "src/greet.rs",
                "Tune greet behavior for the requested change carefully now.",
                vec![],
            ),
        ],
        json!([{"from_node": 1, "to_node": 0, "edge_type": "DependsOn", "reason": "greet flows through alpha first"}]),
        json!([[0], [1]]),
        json!([0, 1]),
    );
    let mut actions = vec![
        text_action(&orient_text(&[&alpha], &[&alpha_test], "Simple")),
        structured_action(&plan),
        edit_action("src/lib.rs", ALPHA_OLD, ALPHA_NEW),
        run_action(&["alpha_is_one"]),
        text_action("alpha done"),
        // EXECUTE burn turns until its limit (3) forces VERIFY.
        // (Two text-only turns: rounds chain within a turn, so
        // each text action is its own turn.)
        text_action("checking alpha again"),
        text_action("still checking"),
        // VERIFY entries: completion rejected (greet node
        // incomplete); trailing text ends each VERIFY turn so
        // the rejection lands and re-entry is planned. The
        // EXECUTE limit bounces straight back to VERIFY.
        tc_action("attempt one"),
        text_action("attempted one"),
        tc_action("attempt two"),
        text_action("attempted two"),
        // Third rejection: no re-entry planned; text turns burn
        // the VERIFY limit (5) -> forced assessment -> Halted.
        tc_action("attempt three"),
        text_action("reporting failure"),
        text_action("still reporting"),
    ];
    actions.extend(plan_tail());
    h.script(actions).await;
    let result = h.run().await;
    assert_eq!(result, LoopResult::Halted);
    assert_eq!(h.trace_count("TASK_COMPLETE_REJECTED"), 3);
    assert_eq!(h.trace_count("TASK_COMPLETE_ACCEPTED"), 0);
    assert_eq!(h.state.verify_state.cycles, 2);
    let (status, _completed_at, _turns, _tokens) = session_status(&h);
    assert_eq!(status, "HALTED");
    h.cleanup();
}
