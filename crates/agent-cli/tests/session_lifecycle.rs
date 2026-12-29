//! Guide integration tests 8 and 9: full CLI session lifecycle and
//! newest-first session listing against a real SQLite file.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::thread;

use serde_json::json;

fn temp_project(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("agent-it-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join(".git")).expect("create temp project");
    // Sub-phase 3.3: run.rs now uses the real tools + DdeGate, so
    // the scripted cycle edits src/module0.rs ("a" → "b") and runs
    // a real `cargo test`. Minimal real Rust project: one passing
    // test so TESTS_PASS is satisfied in the VERIFY phase.
    fs::create_dir_all(dir.join("src")).expect("create src");
    fs::write(dir.join("src/module0.rs"), "a\n").expect("write module0");
    fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname = \"lifecycle-fixture\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    )
    .expect("write Cargo.toml");
    fs::write(
        dir.join("src/lib.rs"),
        "pub fn fixture_value() -> i32 { 1 }\n\n#[cfg(test)]\nmod tests {\n    #[test]\n    fn fixture_passes() { assert_eq!(super::fixture_value(), 1); }\n}\n",
    )
    .expect("write lib.rs");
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
    let chat_index = Arc::new(AtomicUsize::new(0));
    thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = match stream {
                Ok(s) => s,
                Err(_) => continue,
            };
            let mut buffer = [0u8; 8192];
            let count = stream.read(&mut buffer).unwrap_or(0);
            let request = String::from_utf8_lossy(&buffer[..count]);
            if request.contains("/api/tags") {
                respond(
                    &mut stream,
                    "{\"models\":[{\"name\":\"qwen2.5-coder:14b\",\"size\":8986806656,\"details\":{\"family\":\"qwen2\",\"parameter_size\":\"14B\",\"quantization_level\":\"Q4_K_M\"}},{\"name\":\"nomic-embed-text:latest\",\"size\":274302450,\"details\":{\"family\":\"nomic\",\"parameter_size\":\"137M\",\"quantization_level\":\"F16\"}}]}",
                );
            } else if request.contains("/api/chat") {
                // Sub-phase 3.1: `agent run` now drives the PHA loop,
                // so /api/chat serves a scripted full cycle:
                // ORIENT TaskPlan text → PLAN plan JSON → EXECUTE
                // edit/run_tests/task_complete → VERIFY task_complete.
                let idx = chat_index.fetch_add(1, Ordering::SeqCst);
                respond(&mut stream, &chat_response(idx));
            } else {
                respond(&mut stream, "{\"version\":\"0.17.3\"}");
            }
        }
    });
    format!("http://{addr}")
}

const CHAT_MODEL: &str = "qwen2.5-coder:14b";

fn text_chunk(content: &str) -> String {
    json!({
        "model": CHAT_MODEL,
        "message": {"role": "assistant", "content": content},
        "done": false,
    })
    .to_string()
}

fn tool_chunk(name: &str, arguments: serde_json::Value) -> String {
    json!({
        "model": CHAT_MODEL,
        "message": {"role": "assistant", "content": "", "tool_calls": [
            {"function": {"name": name, "arguments": arguments}}
        ]},
        "done": false,
    })
    .to_string()
}

fn finish_line() -> String {
    json!({
        "model": CHAT_MODEL,
        "message": {"role": "assistant", "content": ""},
        "done": true,
        "done_reason": "stop",
        "prompt_eval_count": 10,
        "eval_count": 5,
    })
    .to_string()
}

/// Scripted /api/chat responses for one full PHA cycle (3.1).
fn chat_response(index: usize) -> String {
    // Sub-phase 3.4: the project is indexed before the loop, so
    // the scripted TaskPlan must name real graph entities
    // (fixture_value / tests::fixture_passes in src/lib.rs) or
    // the ORIENT quality gate holds the transition.
    let taskplan = "Analysis complete.\n\n```json\n\
        {\"target_entities\": [\"fixture_value\"], \
         \"dependency_entities\": [], \
         \"test_entities\": [\"tests::fixture_passes\"], \"risk_flags\": [], \
         \"estimated_complexity\": \"Simple\"}\n```";
    let plan = json!({
        "nodes": [{
            "node_id": 0, "entity_name": "entity0",
            "qualified_name": "crate::module0::entity0",
            "file_path": "src/module0.rs", "change_type": "Fix",
            "change_description": "Fix entity0 to handle the new input contract",
            "covering_tests": [], "estimated_complexity_score": 2,
            "community_id": 1, "is_database_entity": false,
            "is_test_entity": false, "must_edit": true,
        }],
        "edges": [], "parallel_groups": [[0]], "topological_order": [0],
        "complexity": "Simple", "token_budget": 15000,
        "multi_agent_viable": false, "estimated_turns": 4,
    });
    let lines: Vec<String> = match index {
        0 => vec![text_chunk(taskplan), finish_line()],
        1 => vec![json!({
            "model": CHAT_MODEL,
            "message": {"role": "assistant", "content": plan.to_string()},
            "done": true, "prompt_eval_count": 100, "eval_count": 50,
        })
        .to_string()],
        2 => vec![
            tool_chunk(
                "edit_file",
                json!({"path": "src/module0.rs", "old_text": "a", "new_text": "b"}),
            ),
            finish_line(),
        ],
        3 => vec![
            tool_chunk("run_tests", json!({"scope": "file"})),
            finish_line(),
        ],
        // Sub-phase 3.6: the EXECUTE turn ends with text; the
        // detector completes the node post-turn and transitions to
        // VERIFY, where the scripted task_complete (index 5) is the
        // accepting one.
        4 => vec![text_chunk("edit and tests done"), finish_line()],
        5 => vec![
            tool_chunk("task_complete", json!({"summary": "verified"})),
            finish_line(),
        ],
        _ => vec![text_chunk("ok"), finish_line()],
    };
    format!("{}\n", lines.join("\n"))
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
        // Sub-phase 3.6: the scripted edit (a -> b) must apply on
        // every run for the detector to complete the node, so reset
        // the fixture file between runs.
        fs::write(root.join("src/module0.rs"), "a\n").expect("reset fixture file");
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

/// Sub-phase 3.7 (T14): a completed run records completion
/// evidence on the task_plans row with verdict COMPLETE.
#[test]
fn completed_run_writes_completion_evidence() {
    let root = temp_project("evidence");
    let out = run_agent(&root, &["run", "evidence task"]);
    assert!(
        out.status.success(),
        "agent run failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let conn = rusqlite::Connection::open(root.join(".agent").join("agent.db")).expect("open db");
    let evidence: Option<String> = conn
        .query_row(
            "SELECT completion_evidence FROM task_plans \
             WHERE completion_evidence IS NOT NULL ORDER BY rowid DESC LIMIT 1",
            [],
            |r| r.get(0),
        )
        .expect("evidence row");
    let evidence = evidence.expect("completion_evidence present");
    let parsed: serde_json::Value = serde_json::from_str(&evidence).expect("evidence JSON");
    assert_eq!(parsed["verdict"], "COMPLETE", "{evidence}");
    assert_eq!(parsed["dde_criteria"]["tests_pass"], "PASS", "{evidence}");
    assert!(
        parsed["files_modified"].as_array().is_some_and(|a| a
            .iter()
            .any(|f| f.as_str().is_some_and(|s| s.contains("module0")))),
        "{evidence}"
    );
    let _ = fs::remove_dir_all(&root);
}

/// Sub-phase 3.7 (T15): `session show` renders phase progression
/// and the DDE section; `--json` emits session/phases/evidence;
/// an unknown id fails.
#[test]
fn session_show_renders_evidence_and_json() {
    let root = temp_project("show");
    let out = run_agent(&root, &["run", "show task"]);
    assert!(
        out.status.success(),
        "agent run failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let conn = rusqlite::Connection::open(root.join(".agent").join("agent.db")).expect("open db");
    let session_id: String = conn
        .query_row("SELECT session_id FROM sessions LIMIT 1", [], |r| r.get(0))
        .expect("session id");

    let out = run_agent(&root, &["session", "show", &session_id]);
    assert!(
        out.status.success(),
        "session show failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("DDE verification:"), "stdout:\n{stdout}");
    assert!(stdout.contains("TESTS_PASS:"), "stdout:\n{stdout}");
    assert!(stdout.contains("Phase progression:"), "stdout:\n{stdout}");
    assert!(stdout.contains("ORIENT"), "stdout:\n{stdout}");

    let out = run_agent(&root, &["session", "show", &session_id, "--json"]);
    assert!(out.status.success(), "session show --json failed");
    let parsed: serde_json::Value = serde_json::from_slice(&out.stdout).expect("show JSON output");
    assert_eq!(parsed["session"]["session_id"], session_id);
    assert!(parsed["phases"].is_array(), "{parsed}");
    assert_eq!(parsed["evidence"]["verdict"], "COMPLETE", "{parsed}");

    let out = run_agent(&root, &["session", "show", "no-such-session-id"]);
    assert!(!out.status.success(), "unknown session must fail");

    let _ = fs::remove_dir_all(&root);
}
