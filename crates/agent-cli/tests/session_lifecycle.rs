//! Guide integration tests 8 and 9: full CLI session lifecycle and
//! newest-first session listing against a real SQLite file.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread;

fn temp_project(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("agent-it-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join(".git")).expect("create temp project");
    dir
}

/// Sub-phase 2.1: `agent run` fail-fast health-checks Ollama before creating
/// the session, so lifecycle tests point `AGENT_OLLAMA_HOST` at a mock that
/// reports one generative + one embedding model (FullCapability).
fn mock_ollama_host() -> String {
    fn respond(stream: &mut TcpStream, body: &str) {
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        let _ = stream.write_all(response.as_bytes());
    }
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock ollama");
    let addr = listener.local_addr().expect("mock ollama addr");
    thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = match stream {
                Ok(s) => s,
                Err(_) => continue,
            };
            let mut buffer = [0u8; 2048];
            let count = stream.read(&mut buffer).unwrap_or(0);
            let request = String::from_utf8_lossy(&buffer[..count]);
            if request.contains("/api/tags") {
                respond(
                    &mut stream,
                    "{\"models\":[{\"name\":\"qwen2.5-coder:14b\",\"size\":8986806656,\"details\":{\"family\":\"qwen2\",\"parameter_size\":\"14B\",\"quantization_level\":\"Q4_K_M\"}},{\"name\":\"nomic-embed-text:latest\",\"size\":274302450,\"details\":{\"family\":\"nomic\",\"parameter_size\":\"137M\",\"quantization_level\":\"F16\"}}]}",
                );
            } else {
                respond(&mut stream, "{\"version\":\"0.17.3\"}");
            }
        }
    });
    format!("http://{addr}")
}

fn run_agent(root: &Path, args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_agent"))
        .current_dir(root)
        .env("AGENT_OLLAMA_HOST", mock_ollama_host())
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

    // Sub-phase 2.2 (guide test 16 adapted): exactly one TIER_ASSIGNMENT
    // row; tier3 is the mock's only generative model; tier log lines on
    // stdout (TUI info panel deferred to Phase 3 per the 2.1 deviation).
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("Tier assignment:"), "stdout:\n{stdout}");
    let tier_count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM action_trace WHERE session_id = ?1 AND action_type = 'TIER_ASSIGNMENT'",
            rusqlite::params![session_id],
            |r| r.get(0),
        )
        .expect("tier count");
    assert_eq!(tier_count, 1);
    let tier3: String = conn
        .query_row(
            "SELECT json_extract(payload, '$.tier3_model') FROM action_trace WHERE action_type = 'TIER_ASSIGNMENT'",
            [],
            |r| r.get(0),
        )
        .expect("tier3 from payload");
    assert_eq!(tier3, "qwen2.5-coder:14b");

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
