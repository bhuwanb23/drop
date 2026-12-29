#![allow(clippy::unwrap_used, clippy::panic, clippy::expect_used)]
//! Sub-phase 3.8 consistency-verifier tests (T5–T8): git branch
//! hard-block, same-commit pass, changed-file confirmation,
//! reverted completed-node re-queue.

mod common;

use std::path::Path;
use std::process::Command;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;

use agent_core::types::NodeId;
use common::orient_harness::{
    node_json, orient_text, setup_execute, structured_action, text_action, tool_action, Harness,
};
use common::tool_fixture::INDEXED_FILES;
use common::{test_assignment, MockAction};
use serde_json::{json, Value};
use session::pha::resume::{load_resume_state, ResumeOptions};
use session::pha::resume_check::verify_consistency;
use session::pha::LoopResult;

fn plan_json(nodes: Vec<Value>, topo: Value) -> String {
    json!({
        "nodes": nodes,
        "edges": [],
        "parallel_groups": [[0]],
        "topological_order": topo,
        "complexity": "Simple",
        "token_budget": 15000,
        "multi_agent_viable": false,
        "estimated_turns": 3
    })
    .to_string()
}

const ALPHA_OLD: &str = "pub fn alpha() -> i32 { 1 }";
const ALPHA_NEW: &str = "pub fn alpha() -> i32 {\n    // 3.8 tuned behavior\n    1\n}";

async fn interrupted_harness(tag: &str) -> Harness {
    let mut h = setup_execute(tag, "fix the alpha helper", &INDEXED_FILES, 20, 1).await;
    h.state.phase_limits.verify_max = 5;
    let (alpha, alpha_test) = h.names("alpha");
    let node = node_json(
        0,
        "alpha",
        &alpha,
        "src/lib.rs",
        "Tune alpha behavior for the requested change carefully now.",
        vec!["alpha_is_one".to_string()],
    );
    let actions: Vec<MockAction> = vec![
        text_action(&orient_text(&[&alpha], &[&alpha_test], "Simple")),
        structured_action(&plan_json(vec![node], json!([0]))),
        tool_action(
            "edit_file",
            json!({"path": "src/lib.rs", "old_text": ALPHA_OLD, "new_text": ALPHA_NEW}),
        ),
        tool_action("run_tests", json!({"targets": ["alpha_is_one"]})),
        text_action("node done"),
        tool_action("run_tests", json!({"targets": []})),
        tool_action("run_tests", json!({"targets": []})),
        tool_action("task_complete", json!({"summary": "done"})),
    ];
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

fn git(root: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .current_dir(root)
        .args(args)
        .env("GIT_CONFIG_GLOBAL", "NUL")
        .env("GIT_CONFIG_SYSTEM", "NUL")
        .output()
        .expect("git command");
    assert!(
        out.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

/// Init a repo in the fixture dir, commit everything, and stamp
/// the sessions row with the current branch/HEAD (or `branch`).
fn init_repo(h: &Harness, branch_override: Option<&str>) -> (String, String) {
    git(&h.fx.dir, &["init", "-q"]);
    git(&h.fx.dir, &["config", "user.email", "test@example.com"]);
    git(&h.fx.dir, &["config", "user.name", "Test"]);
    git(&h.fx.dir, &["add", "-A"]);
    git(
        &h.fx.dir,
        &[
            "-c",
            "commit.gpgsign=false",
            "commit",
            "-q",
            "-m",
            "fixture",
        ],
    );
    let branch = git(&h.fx.dir, &["branch", "--show-current"]);
    let head = git(&h.fx.dir, &["rev-parse", "HEAD"]);
    let stamped = branch_override.unwrap_or(&branch);
    h.conn
        .execute(
            "UPDATE sessions SET git_branch = ?1, git_commit = ?2 WHERE session_id = ?3",
            rusqlite::params![stamped, head, h.fx.session_id.to_string()],
        )
        .unwrap();
    (branch, head)
}

fn load_and_verify(h: &Harness) -> session::pha::resume_check::ConsistencyReport {
    // NOTE: verify needs &mut state; load returns owned state by
    // value inside ResumedSession — destructure via a mutable local.
    let mut resumed = load_resume_state(
        &h.conn,
        &h.fx.session_id,
        &h.config.phases,
        &test_assignment(),
        Arc::clone(&h.fx.tracer),
        &ResumeOptions {
            budget_override: None,
            config_budget: 35_000,
            restart_phase: None,
        },
    )
    .unwrap();
    let report = verify_consistency(
        &h.conn,
        &h.fx.session_id,
        &mut resumed.state,
        &resumed.budget,
        resumed.budget_was_raised,
        &h.fx.dir,
        resumed.git_branch.as_deref(),
        resumed.git_commit.as_deref(),
    );
    // Stash the mutated state back out through a thread-local is
    // ugly; T8 uses its own inline flow instead.
    let _ = &resumed.state;
    report
}

/// T5 — same branch + same HEAD passes without blocking.
#[tokio::test]
async fn t5_same_commit_passes() {
    let h = interrupted_harness("c5").await;
    init_repo(&h, None);
    let report = load_and_verify(&h);
    assert!(!report.block_resume, "report: {report:?}");
    assert!(
        report.git_note.is_none(),
        "git_note should be None on exact match: {:?}",
        report.git_note
    );
    h.cleanup();
}

/// T6 — branch change hard-blocks resume.
#[tokio::test]
async fn t6_branch_change_blocks() {
    let h = interrupted_harness("c6").await;
    init_repo(&h, Some("some-other-branch"));
    let report = load_and_verify(&h);
    assert!(report.block_resume, "report: {report:?}");
    let note = report.git_note.expect("git block note");
    assert!(note.contains("branch changed"), "{note}");
    h.cleanup();
}

/// T7 — changed file on an incomplete node requires confirmation;
/// on a completed node it only warns.
#[tokio::test]
async fn t7_changed_files_confirmation() {
    let h = interrupted_harness("c7").await;
    // edit_file does not populate read_cache; fabricate the row
    // the session would have recorded for the pre-edit content.
    let recorded = knowledge::extract::body_hash("pub fn alpha() -> i32 { 1 }");
    h.conn
        .execute(
            "INSERT OR REPLACE INTO read_cache \
             (file_path, content_hash, last_read_at, session_id, line_count) \
             VALUES ('src/lib.rs', ?1, 1, ?2, 1)",
            rusqlite::params![recorded, h.fx.session_id.to_string()],
        )
        .unwrap();
    // Completed-node change: warn only.
    {
        let mut resumed = load_resume_state(
            &h.conn,
            &h.fx.session_id,
            &h.config.phases,
            &test_assignment(),
            Arc::clone(&h.fx.tracer),
            &ResumeOptions {
                budget_override: None,
                config_budget: 35_000,
                restart_phase: None,
            },
        )
        .unwrap();
        assert!(
            resumed
                .state
                .execute_state
                .completed_node_ids
                .contains(&NodeId(0)),
            "node 0 should be completed in restored state"
        );
        let report = verify_consistency(
            &h.conn,
            &h.fx.session_id,
            &mut resumed.state,
            &resumed.budget,
            resumed.budget_was_raised,
            &h.fx.dir,
            resumed.git_branch.as_deref(),
            resumed.git_commit.as_deref(),
        );
        assert!(!report.user_confirmation_required, "{report:?}");
        assert!(
            report
                .file_changes
                .iter()
                .any(|(_p, kind)| kind == "completed"),
            "expected completed file change: {report:?}"
        );
    }
    // Incomplete-node change: confirmation required.
    {
        let mut resumed = load_resume_state(
            &h.conn,
            &h.fx.session_id,
            &h.config.phases,
            &test_assignment(),
            Arc::clone(&h.fx.tracer),
            &ResumeOptions {
                budget_override: None,
                config_budget: 35_000,
                restart_phase: None,
            },
        )
        .unwrap();
        resumed
            .state
            .execute_state
            .completed_node_ids
            .remove(&NodeId(0));
        std::fs::write(
            h.fx.dir.join("src/lib.rs"),
            format!(
                "{}\n// touched after interruption\n",
                std::fs::read_to_string(h.fx.dir.join("src/lib.rs")).unwrap()
            ),
        )
        .unwrap();
        let report = verify_consistency(
            &h.conn,
            &h.fx.session_id,
            &mut resumed.state,
            &resumed.budget,
            resumed.budget_was_raised,
            &h.fx.dir,
            resumed.git_branch.as_deref(),
            resumed.git_commit.as_deref(),
        );
        assert!(report.user_confirmation_required, "{report:?}");
        assert!(
            report
                .file_changes
                .iter()
                .any(|(_p, kind)| kind == "incomplete"),
            "{report:?}"
        );
    }
    h.cleanup();
}

/// T8 — completed node whose file vanished is reverted and
/// re-queued (current_node_index recomputed to 0).
#[tokio::test]
async fn t8_reverted_node_requeued() {
    let h = interrupted_harness("c8").await;
    std::fs::remove_file(h.fx.dir.join("src/lib.rs")).unwrap();
    let mut resumed = load_resume_state(
        &h.conn,
        &h.fx.session_id,
        &h.config.phases,
        &test_assignment(),
        Arc::clone(&h.fx.tracer),
        &ResumeOptions {
            budget_override: None,
            config_budget: 35_000,
            restart_phase: None,
        },
    )
    .unwrap();
    assert!(
        resumed
            .state
            .execute_state
            .completed_node_ids
            .contains(&NodeId(0)),
        "precondition: node 0 completed"
    );
    let report = verify_consistency(
        &h.conn,
        &h.fx.session_id,
        &mut resumed.state,
        &resumed.budget,
        resumed.budget_was_raised,
        &h.fx.dir,
        resumed.git_branch.as_deref(),
        resumed.git_commit.as_deref(),
    );
    assert!(report.reverted_nodes.contains(&NodeId(0)), "{report:?}");
    assert!(
        !resumed
            .state
            .execute_state
            .completed_node_ids
            .contains(&NodeId(0)),
        "node must be removed from completed set"
    );
    assert_eq!(resumed.state.execute_state.current_node_index, 0);
    h.cleanup();
}
