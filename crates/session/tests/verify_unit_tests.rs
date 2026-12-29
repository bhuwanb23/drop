#![allow(clippy::unwrap_used, clippy::panic, clippy::expect_used)]
//! Sub-phase 3.7 VERIFY unit tests: DDE criterion evaluation over
//! fabricated action_trace rows (T2–T7) plus wrapper equivalence.

mod common;

use agent_core::types::CriteriaResult;
use common::orient_harness::{setup, Harness};
use serde_json::json;
use session::pha::dde::{evaluate_dde, failing_criteria, missing_criteria, unmet_criteria};

fn insert_trace(
    h: &Harness,
    phase: &str,
    action_type: &str,
    tool_name: Option<&str>,
    call_id: Option<&str>,
    tool_input: Option<String>,
    tool_output: Option<String>,
) {
    let trace_id = uuid::Uuid::new_v4().to_string();
    h.conn
        .execute(
            "INSERT INTO action_trace \
             (trace_id, session_id, turn_number, phase, action_type, \
              tool_name, tool_call_id, tool_input, tool_output, created_at) \
             VALUES (?1, ?2, 1, ?3, ?4, ?5, ?6, ?7, ?8, 1)",
            rusqlite::params![
                trace_id,
                h.fx.session_id.to_string(),
                phase,
                action_type,
                tool_name,
                call_id,
                tool_input,
                tool_output
            ],
        )
        .unwrap();
}

fn edit_result(h: &Harness, success: bool) {
    let output = json!({
        "result": {"success": success, "path": "src/lib.rs"}
    })
    .to_string();
    insert_trace(
        h,
        "EXECUTE",
        "TOOL_RESULT",
        Some("edit_file"),
        None,
        None,
        Some(output),
    );
}

fn run_tests_result(h: &Harness, phase: &str, pass: u64, fail: u64, failing: &[&str]) {
    let results: Vec<_> = failing
        .iter()
        .map(|name| json!({"name": name, "passed": false}))
        .collect();
    let output = json!({
        "result": {"pass_count": pass, "fail_count": fail, "results": results}
    })
    .to_string();
    insert_trace(
        h,
        phase,
        "TOOL_RESULT",
        Some("run_tests"),
        None,
        None,
        Some(output),
    );
}

fn lint_rows(h: &Harness, exit_code: i64) {
    let input = json!({"command": "cargo clippy"}).to_string();
    insert_trace(
        h,
        "VERIFY",
        "TOOL_CALL",
        Some("run_command"),
        Some("lint-call-1"),
        Some(input),
        None,
    );
    let output = json!({
        "result": {"exit_code": exit_code, "stdout": "error: bad style\n", "stderr": ""}
    })
    .to_string();
    insert_trace(
        h,
        "VERIFY",
        "TOOL_RESULT",
        Some("run_command"),
        Some("lint-call-1"),
        None,
        Some(output),
    );
}

fn insert_plan(h: &Harness, nodes_json: &str) {
    h.conn
        .execute(
            "INSERT INTO task_plans \
             (plan_id, session_id, complexity, token_budget, nodes, edges, \
              parallel_groups, critical_path, created_at) \
             VALUES (?1, ?2, 'Simple', 1000, ?3, '[]', '[]', '[]', 1)",
            rusqlite::params![
                uuid::Uuid::new_v4().to_string(),
                h.fx.session_id.to_string(),
                nodes_json
            ],
        )
        .unwrap();
}

/// T2 — ENTITY_EDITED passes with a successful traced edit whose
/// file exists under the project root.
#[tokio::test]
async fn t2_entity_edited_pass() {
    let h = setup("v2", "fix alpha", None).await;
    edit_result(&h, true);
    let dde = evaluate_dde(&h.conn, &h.fx.session_id, &h.fx.dir);
    assert_eq!(dde.entity_edited, CriteriaResult::Pass);
    h.cleanup();
}

/// T3 — ENTITY_EDITED fails with no edits, and with only failed
/// edits.
#[tokio::test]
async fn t3_entity_edited_failures() {
    let h = setup("v3a", "fix alpha", None).await;
    let dde = evaluate_dde(&h.conn, &h.fx.session_id, &h.fx.dir);
    match &dde.entity_edited {
        CriteriaResult::Fail { reason } => {
            assert!(reason.contains("No successful file edits"), "{reason}");
        }
        other => panic!("expected Fail, got {other:?}"),
    }
    h.cleanup();

    let h = setup("v3b", "fix alpha", None).await;
    edit_result(&h, false);
    let dde = evaluate_dde(&h.conn, &h.fx.session_id, &h.fx.dir);
    assert!(
        matches!(dde.entity_edited, CriteriaResult::Fail { .. }),
        "failed-only edits must fail ENTITY_EDITED: {:?}",
        dde.entity_edited
    );
    h.cleanup();
}

/// T4 — TESTS_PASS passes on a clean latest run; T5 — fails with
/// named failures, and a VERIFY-phase run wins over a newer
/// EXECUTE-phase pass.
#[tokio::test]
async fn t4_t5_tests_pass() {
    let h = setup("v4", "fix alpha", None).await;
    run_tests_result(&h, "EXECUTE", 2, 0, &[]);
    let dde = evaluate_dde(&h.conn, &h.fx.session_id, &h.fx.dir);
    assert_eq!(dde.tests_pass, CriteriaResult::Pass);
    h.cleanup();

    let h = setup("v5", "fix alpha", None).await;
    run_tests_result(&h, "VERIFY", 1, 1, &["beta_is_two"]);
    // A newer EXECUTE-phase pass must not override the VERIFY run.
    run_tests_result(&h, "EXECUTE", 3, 0, &[]);
    let dde = evaluate_dde(&h.conn, &h.fx.session_id, &h.fx.dir);
    match &dde.tests_pass {
        CriteriaResult::Fail { reason } => {
            assert!(reason.contains("beta_is_two"), "{reason}");
        }
        other => panic!("expected Fail, got {other:?}"),
    }
    h.cleanup();

    let h = setup("v5b", "fix alpha", None).await;
    let dde = evaluate_dde(&h.conn, &h.fx.session_id, &h.fx.dir);
    match &dde.tests_pass {
        CriteriaResult::Fail { reason } => {
            assert!(reason.contains("never called"), "{reason}");
        }
        other => panic!("expected Fail, got {other:?}"),
    }
    h.cleanup();
}

/// T6 — LINT_PASS is NotRequired when no lint ran in VERIFY;
/// T7 — a failing lint exits Fail (with output tail), a clean
/// lint passes.
#[tokio::test]
async fn t6_t7_lint_pass() {
    let h = setup("v6", "fix alpha", None).await;
    let dde = evaluate_dde(&h.conn, &h.fx.session_id, &h.fx.dir);
    assert!(matches!(dde.lint_pass, CriteriaResult::NotRequired { .. }));
    h.cleanup();

    let h = setup("v7a", "fix alpha", None).await;
    lint_rows(&h, 1);
    let dde = evaluate_dde(&h.conn, &h.fx.session_id, &h.fx.dir);
    match &dde.lint_pass {
        CriteriaResult::Fail { reason } => {
            assert!(reason.contains("exited 1"), "{reason}");
            assert!(reason.contains("error: bad style"), "{reason}");
        }
        other => panic!("expected Fail, got {other:?}"),
    }
    h.cleanup();

    let h = setup("v7b", "fix alpha", None).await;
    lint_rows(&h, 0);
    let dde = evaluate_dde(&h.conn, &h.fx.session_id, &h.fx.dir);
    assert_eq!(dde.lint_pass, CriteriaResult::Pass);
    h.cleanup();
}

/// CALLER_UPDATED is always NotRequired in Phase 3 (user
/// decision), regardless of other criteria.
#[tokio::test]
async fn caller_updated_always_not_required() {
    let h = setup("vcu", "fix alpha", None).await;
    edit_result(&h, true);
    run_tests_result(&h, "VERIFY", 1, 0, &[]);
    lint_rows(&h, 0);
    let dde = evaluate_dde(&h.conn, &h.fx.session_id, &h.fx.dir);
    assert!(matches!(
        dde.caller_updated,
        CriteriaResult::NotRequired { .. }
    ));
    h.cleanup();
}

/// ALL_NODES_COMPLETE compares NODE_COMPLETION_DETECTED count
/// against the stored plan node count.
#[tokio::test]
async fn all_nodes_complete_counts() {
    let h = setup("vanc", "fix alpha", None).await;
    insert_plan(&h, "[{\"node_id\":0},{\"node_id\":1}]");
    let completion = |h: &Harness| {
        insert_trace(
            h,
            "EXECUTE",
            "NODE_COMPLETION_DETECTED",
            None,
            None,
            None,
            None,
        );
    };
    let dde = evaluate_dde(&h.conn, &h.fx.session_id, &h.fx.dir);
    assert!(matches!(
        dde.all_nodes_complete,
        CriteriaResult::Fail { .. }
    ));

    completion(&h);
    let dde = evaluate_dde(&h.conn, &h.fx.session_id, &h.fx.dir);
    match &dde.all_nodes_complete {
        CriteriaResult::Fail { reason } => {
            assert!(reason.contains("1/2"), "{reason}");
        }
        other => panic!("expected Fail, got {other:?}"),
    }

    completion(&h);
    let dde = evaluate_dde(&h.conn, &h.fx.session_id, &h.fx.dir);
    assert_eq!(dde.all_nodes_complete, CriteriaResult::Pass);
    h.cleanup();
}

/// missing_criteria / unmet_criteria / failing_criteria agree:
/// names-only wrapper over the same typed evaluation, guide
/// order, with real detail reasons.
#[tokio::test]
async fn wrappers_agree() {
    let h = setup("vwrap", "fix alpha", None).await;
    let unmet = unmet_criteria(&h.conn, &h.fx.session_id, &h.fx.dir);
    let missing = missing_criteria(&h.conn, &h.fx.session_id, &h.fx.dir);
    let names: Vec<String> = unmet.iter().map(|(n, _)| n.clone()).collect();
    assert_eq!(missing, names);
    assert_eq!(names, vec!["ENTITY_EDITED", "TESTS_PASS"]);
    let dde = evaluate_dde(&h.conn, &h.fx.session_id, &h.fx.dir);
    assert_eq!(failing_criteria(&dde), unmet);
    h.cleanup();
}
