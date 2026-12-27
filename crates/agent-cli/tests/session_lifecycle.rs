//! Guide integration tests 8 and 9: full CLI session lifecycle and
//! newest-first session listing against a real SQLite file.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn temp_project(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("agent-it-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join(".git")).expect("create temp project");
    dir
}

fn run_agent(root: &Path, args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_agent"))
        .current_dir(root)
        .args(["--ci", "--no-color"])
        .args(args)
        .output()
        .expect("run agent binary")
}

#[test]
fn session_lifecycle_trace_has_start_and_end_rows() {
    let root = temp_project("lifecycle");
    let out = run_agent(&root, &["run", "test task"]);
    assert!(
        out.status.success(),
        "agent run failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );

    let conn = rusqlite::Connection::open(root.join(".agent").join("agent.db")).expect("open db");
    let (session_id, task, status): (String, String, String) = conn
        .query_row(
            "SELECT session_id, task_description, status FROM sessions LIMIT 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .expect("session row");
    assert_eq!(task, "test task");
    assert_eq!(status, "COMPLETED");

    let start_count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM action_trace WHERE session_id = ?1 AND action_type = 'SESSION_START'",
            rusqlite::params![session_id],
            |r| r.get(0),
        )
        .expect("start count");
    let end_count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM action_trace WHERE session_id = ?1 AND action_type = 'SESSION_END'",
            rusqlite::params![session_id],
            |r| r.get(0),
        )
        .expect("end count");
    assert_eq!(start_count, 1);
    assert_eq!(end_count, 1);

    let end_session: String = conn
        .query_row(
            "SELECT session_id FROM action_trace WHERE action_type = 'SESSION_END' LIMIT 1",
            [],
            |r| r.get(0),
        )
        .expect("end session id");
    assert_eq!(end_session, session_id);

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn session_list_shows_two_runs_newest_first() {
    let root = temp_project("list");
    for task in ["first task", "second task"] {
        let out = run_agent(&root, &["run", task]);
        assert!(
            out.status.success(),
            "agent run {task} failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
    let out = run_agent(&root, &["session", "list"]);
    assert!(
        out.status.success(),
        "session list failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).expect("session list JSON");
    let rows = json.as_array().expect("array");
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["task_description"], "second task");
    assert_eq!(rows[1]["task_description"], "first task");
    for row in rows {
        assert_eq!(row["status"], "COMPLETED");
        assert!(row["created_at"].is_number());
        assert!(row["completed_at"].is_number());
    }
    assert_ne!(rows[0]["session_id"], rows[1]["session_id"]);

    let _ = fs::remove_dir_all(&root);
}
