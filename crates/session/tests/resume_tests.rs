#![allow(clippy::unwrap_used, clippy::panic, clippy::expect_used)]
//! Sub-phase 3.8 resume tests (T1, T2, T4, T9–T13, T18):
//! checkpoint writer, interruption, loader, history replay.
//! Verifier units live in resume_tests2.rs; CLI tests in
//! agent-cli's resume_cli_tests.rs.

mod common;

use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;

use agent_core::types::NodeId;
use common::orient_harness::{
    node_json, orient_text, plan_tail, setup, setup_execute, structured_action, text_action,
    tool_action, Harness,
};
use common::tool_fixture::INDEXED_FILES;
use common::{test_assignment, MockAction};
use serde_json::{json, Value};
use session::pha::resume::{load_resume_state, mark_resumed, ResumeOptions, ResumedSession};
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
const ALPHA_NEW: &str = "pub fn alpha() -> i32 {\n    // 3.8 tuned behavior\n    1\n}";

fn single_alpha_plan(alpha: &str) -> String {
    plan_json(vec![alpha_node(alpha)], json!([]), json!([[0]]), json!([0]))
}

fn session_row(h: &Harness) -> (String, i64, Option<i64>, Option<String>, i64) {
    h.conn
        .query_row(
            "SELECT status, coalesce(last_checkpoint_turn, -1), resume_node_index, \
             resume_phase, resume_count FROM sessions WHERE session_id = ?1",
            rusqlite::params![h.fx.session_id.to_string()],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                ))
            },
        )
        .unwrap()
}

fn blob_keys(h: &Harness) -> Vec<String> {
    let mut stmt = h
        .conn
        .prepare("SELECT state_key FROM session_state WHERE session_id = ?1")
        .unwrap();
    let rows = stmt
        .query_map(rusqlite::params![h.fx.session_id.to_string()], |row| {
            row.get::<_, String>(0)
        })
        .unwrap();
    rows.flatten().collect()
}

fn default_opts() -> ResumeOptions {
    ResumeOptions {
        budget_override: None,
        config_budget: 35_000,
        restart_phase: None,
    }
}

fn load(h: &Harness, opts: &ResumeOptions) -> ResumedSession {
    load_resume_state(
        &h.conn,
        &h.fx.session_id,
        &h.config.phases,
        &test_assignment(),
        Arc::clone(&h.fx.tracer),
        opts,
    )
    .unwrap()
}

/// Scripted happy path ending in TaskComplete (verify-style).
async fn happy_actions(h: &Harness) -> Vec<MockAction> {
    let (alpha, alpha_test) = h.names("alpha");
    let mut actions = vec![
        text_action(&orient_text(&[&alpha], &[&alpha_test], "Simple")),
        structured_action(&single_alpha_plan(&alpha)),
        edit_action("src/lib.rs", ALPHA_OLD, ALPHA_NEW),
        run_action(&["alpha_is_one"]),
        text_action("node done"),
        run_action(&[]),
        tool_action("run_command", json!({"command": "cargo clippy"})),
        tc_action("execute done"),
    ];
    actions.extend(plan_tail());
    actions
}

/// T1 — EXECUTE interval checkpoint writes session_state blobs,
/// sessions resume columns, and a parseable task_plans payload.
#[tokio::test]
async fn t1_interval_checkpoint_blobs() {
    let mut h = setup_execute("r1", "fix the alpha helper", &INDEXED_FILES, 20, 1).await;
    h.state.phase_limits.verify_max = 5;
    let actions = happy_actions(&h).await;
    h.script(actions).await;
    let result = h.run().await;
    assert_eq!(result, LoopResult::TaskComplete);
    let keys = blob_keys(&h);
    for expected in [
        "execute_completed_nodes",
        "execute_node_attempts",
        "budget_tracker_state",
        "plan_progress",
        "orient_accumulated_state",
    ] {
        assert!(
            keys.iter().any(|k| k == expected),
            "missing blob {expected}: {keys:?}"
        );
    }
    let (_status, checkpoint_turn, resume_node_index, resume_phase, _rc) = session_row(&h);
    assert!(
        checkpoint_turn > 0,
        "last_checkpoint_turn={checkpoint_turn}"
    );
    assert!(resume_node_index.is_some(), "resume_node_index missing");
    assert!(
        matches!(resume_phase.as_deref(), Some("EXECUTE") | Some("VERIFY")),
        "resume_phase={resume_phase:?}"
    );
    let payload_text: String = h
        .conn
        .query_row(
            "SELECT checkpoint FROM task_plans WHERE checkpoint IS NOT NULL \
             ORDER BY rowid DESC LIMIT 1",
            [],
            |row| row.get(0),
        )
        .unwrap();
    let payload: Value = serde_json::from_str(&payload_text).unwrap();
    assert!(
        payload["turn_at_checkpoint"]
            .as_i64()
            .is_some_and(|t| t > 0),
        "{payload}"
    );
    assert!(payload["completed_node_ids"].is_array(), "{payload}");
    h.cleanup();
}

/// Run that halts at PLAN (invalid structured output): the
/// ORIENT→PLAN transition must have checkpointed resume_phase.
async fn halted_at_plan(tag: &str) -> Harness {
    let mut h = setup(tag, "fix the alpha helper", None).await;
    let (alpha, alpha_test) = h.names("alpha");
    let mut actions = vec![
        tool_action("search_code", json!({"query": "alpha"})),
        text_action(&orient_text(&[&alpha], &[&alpha_test], "Simple")),
    ];
    actions.extend(plan_tail());
    h.script(actions).await;
    let result = h.run().await;
    // Invalid PLAN output ends the loop as Failed; the 3.8
    // transition checkpoint (resume_phase=PLAN + orient blob)
    // is what the loader consumes, so stamp HALTED here as an
    // interruption-marked session would be.
    assert_eq!(result, LoopResult::Failed);
    h.conn
        .execute(
            "UPDATE sessions SET status = 'HALTED', interruption_reason = 'USER_CTRL_C'              WHERE session_id = ?1",
            rusqlite::params![h.fx.session_id.to_string()],
        )
        .unwrap();
    h
}

/// T2 — phase-transition checkpoint: resume_phase=PLAN + orient blob.
#[tokio::test]
async fn t2_transition_checkpoint() {
    let h = halted_at_plan("r2").await;
    let (status, _ct, _idx, resume_phase, _rc) = session_row(&h);
    assert_eq!(status, "HALTED");
    assert_eq!(resume_phase.as_deref(), Some("PLAN"));
    let blob: String = h
        .conn
        .query_row(
            "SELECT state_value FROM session_state WHERE session_id = ?1 \
             AND state_key = 'orient_accumulated_state'",
            rusqlite::params![h.fx.session_id.to_string()],
            |row| row.get(0),
        )
        .unwrap();
    assert!(blob.contains("alpha"), "orient blob: {blob}");
    h.cleanup();
}

/// Interrupted harness: cancel flips once the first CHECKPOINT
/// trace row lands (EXECUTE interval=1), so the loop exits via
/// the interruption arm with HALTED + USER_CTRL_C.
async fn interrupted_harness(tag: &str) -> Harness {
    let mut h = setup_execute(tag, "fix the alpha helper", &INDEXED_FILES, 20, 1).await;
    h.state.phase_limits.verify_max = 5;
    let (alpha, alpha_test) = h.names("alpha");
    let mut actions = vec![
        text_action(&orient_text(&[&alpha], &[&alpha_test], "Simple")),
        structured_action(&single_alpha_plan(&alpha)),
        edit_action("src/lib.rs", ALPHA_OLD, ALPHA_NEW),
        run_action(&["alpha_is_one"]),
        text_action("node done"),
        // VERIFY turns run the real suite (compile+test) —
        // slow enough for the cancel flip to land mid-VERIFY.
        run_action(&[]),
        run_action(&[]),
        tc_action("execute done"),
    ];
    actions.extend(plan_tail());
    h.script(actions).await;
    let cancel = Arc::clone(&h.params.cancel);
    // Flip cancel when the EXECUTE edit lands on disk: the
    // turn (edit -> run_tests -> text) is still in flight, so
    // the loop-top check interrupts right after it with the
    // node completed. File polling avoids DB lock contention.
    let edited_file = h.fx.dir.join("src/lib.rs");
    tokio::spawn(async move {
        for _ in 0..20_000 {
            let landed = std::fs::read_to_string(&edited_file)
                .is_ok_and(|c| c.contains("3.8 tuned behavior"));
            if landed {
                break;
            }
            tokio::time::sleep(Duration::from_millis(2)).await;
        }
        cancel.store(true, Ordering::SeqCst);
    });
    let result = h.run().await;
    assert_eq!(result, LoopResult::Interrupted);
    h
}

/// T4 — loader reconstructs state from a HALTED session;
/// mark_resumed flips status RESUMED + resume_count=1; a
/// COMPLETED session is rejected by the loader.
#[tokio::test]
async fn t4_loader_and_mark_resumed() {
    let h = interrupted_harness("r4").await;
    let (status, _ct, _idx, _phase, count_before) = session_row(&h);
    assert_eq!(status, "HALTED");
    assert_eq!(count_before, 0);

    let resumed = load(&h, &default_opts());
    assert_eq!(resumed.status_before, "HALTED");
    assert_eq!(resumed.resume_count_before, 0);
    assert!(
        resumed
            .state
            .execute_state
            .completed_node_ids
            .contains(&NodeId(0)),
        "completed={:?}",
        resumed.state.execute_state.completed_node_ids
    );
    assert!(resumed.state.turn_counters.execute_turns >= 1);

    mark_resumed(&h.conn, &h.fx.session_id);
    let (status, _ct, _idx, _phase, count) = session_row(&h);
    assert_eq!(status, "RESUMED");
    assert_eq!(count, 1);

    h.conn
        .execute(
            "UPDATE sessions SET status = 'COMPLETED' WHERE session_id = ?1",
            rusqlite::params![h.fx.session_id.to_string()],
        )
        .unwrap();
    let err = match load_resume_state(
        &h.conn,
        &h.fx.session_id,
        &h.config.phases,
        &test_assignment(),
        Arc::clone(&h.fx.tracer),
        &default_opts(),
    ) {
        Ok(_) => panic!("COMPLETED must not load"),
        Err(e) => e,
    };
    assert!(err.to_string().contains("COMPLETED"), "{err}");
    h.cleanup();
}

/// T18 (loader-level) — orient blob restored after a PLAN halt:
/// found entities survive into the reconstructed state.
#[tokio::test]
async fn t18_orient_blob_restored() {
    let h = halted_at_plan("r18").await;
    let (alpha, _alpha_test) = h.names("alpha");
    let resumed = load(&h, &default_opts());
    let found: Vec<&str> = resumed
        .state
        .orient_state
        .found_entities
        .iter()
        .map(|e| e.qualified_name.as_str())
        .collect();
    assert!(
        found.iter().any(|name| name.contains("alpha")),
        "found_entities={found:?} (expected {alpha})"
    );
    h.cleanup();
}
