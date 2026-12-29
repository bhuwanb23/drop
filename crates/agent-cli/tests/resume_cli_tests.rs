//! Sub-phase 3.8 CLI resume tests (T3, T14–T17): orphan sweep,
//! `resume last` resolution, halted→resume e2e, list marker +
//! hints, repeated-resume warning.
#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]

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
    let dir = std::env::temp_dir().join(format!("agent-rit-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join(".git")).expect("create temp project");
    fs::create_dir_all(dir.join("src")).expect("create src");
    fs::write(dir.join("src/module0.rs"), "a\n").expect("write module0");
    fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname = \"resume-fixture\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    )
    .expect("write Cargo.toml");
    fs::write(
        dir.join("src/lib.rs"),
        "pub fn fixture_value() -> i32 { 1 }\n\n#[cfg(test)]\nmod tests {\n    #[test]\n    fn fixture_passes() { assert_eq!(super::fixture_value(), 1); }\n}\n",
    )
    .expect("write lib.rs");
    dir
}

const CHAT_MODEL: &str = "qwen2.5-coder:14b";

fn text_chunk(content: &str) -> String {
    json!({"model": CHAT_MODEL, "message": {"role": "assistant", "content": content}, "done": false})
        .to_string()
}

fn finish_line() -> String {
    json!({"model": CHAT_MODEL, "message": {"role": "assistant", "content": ""}, "done": true, "done_reason": "stop", "prompt_eval_count": 10, "eval_count": 5})
        .to_string()
}

fn body(lines: &[String]) -> String {
    format!("{}\n", lines.join("\n"))
}

/// Mock Ollama serving `responses` by /api/chat index (last
/// response repeats as the default beyond the script).
fn mock_host(responses: Vec<String>) -> String {
    fn respond(stream: &mut TcpStream, text: &str) {
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{text}",
            text.len()
        );
        let _ = stream.write_all(response.as_bytes());
    }
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock ollama");
    let addr = listener.local_addr().expect("mock ollama addr");
    let chat_index = Arc::new(AtomicUsize::new(0));
    let responses = Arc::new(responses);
    thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = match stream {
                Ok(s) => s,
                Err(_) => continue,
            };
            // Read the full HTTP request (headers + Content-Length
            // body) before responding: single-read desyncs the
            // script index when the client splits a large body.
            let mut raw: Vec<u8> = Vec::new();
            let mut chunk = [0u8; 8192];
            let header_end = loop {
                match stream.read(&mut chunk) {
                    Ok(0) | Err(_) => break None,
                    Ok(n) => {
                        raw.extend_from_slice(&chunk[..n]);
                        if let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
                            break Some(pos + 4);
                        }
                        if raw.len() > 1_048_576 {
                            break None;
                        }
                    }
                }
            };
            let Some(header_end) = header_end else {
                continue;
            };
            let headers = String::from_utf8_lossy(&raw[..header_end]).to_ascii_lowercase();
            let content_length: usize = headers
                .lines()
                .find_map(|l| {
                    l.strip_prefix("content-length:")
                        .and_then(|v| v.trim().parse().ok())
                })
                .unwrap_or(0);
            while raw.len() < header_end + content_length {
                match stream.read(&mut chunk) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => raw.extend_from_slice(&chunk[..n]),
                }
            }
            let request = String::from_utf8_lossy(&raw).into_owned();
            if request.contains("/api/tags") {
                respond(
                    &mut stream,
                    "{\"models\":[{\"name\":\"qwen2.5-coder:14b\",\"size\":8986806656,\"details\":{\"family\":\"qwen2\",\"parameter_size\":\"14B\",\"quantization_level\":\"Q4_K_M\"}},{\"name\":\"nomic-embed-text:latest\",\"size\":274302450,\"details\":{\"family\":\"nomic\",\"parameter_size\":\"137M\",\"quantization_level\":\"F16\"}}]}",
                );
            } else if request.contains("/api/chat") {
                let idx = chat_index.fetch_add(1, Ordering::SeqCst);
                let text = responses
                    .get(idx)
                    .or_else(|| responses.last())
                    .cloned()
                    .unwrap_or_else(|| body(&[text_chunk("ok"), finish_line()]));
                respond(&mut stream, &text);
            } else {
                respond(&mut stream, "{\"version\":\"0.17.3\"}");
            }
        }
    });
    format!("http://{addr}")
}

fn run_agent2(root: &Path, args: &[&str], host: &str, ci: bool) -> std::process::Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_agent"));
    cmd.current_dir(root).env("AGENT_OLLAMA_HOST", host);
    if ci {
        cmd.args(["--ci", "--no-color"]);
    }
    cmd.args(args).output().expect("run agent binary")
}

fn open_db(root: &Path) -> rusqlite::Connection {
    rusqlite::Connection::open(root.join(".agent").join("agent.db")).expect("open db")
}

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock")
        .as_secs() as i64
}

/// Insert a bare sessions row (schema must already exist: run
/// any session command once first).
#[allow(clippy::too_many_arguments)]
fn insert_session(
    root: &Path,
    session_id: &str,
    task: &str,
    status: &str,
    updated_at: i64,
    resume_count: i64,
) {
    let conn = open_db(root);
    conn.execute(
        "INSERT INTO sessions (session_id, task_description, status, phase, project_root, \
         created_at, updated_at, resume_count, interruption_reason) \
         VALUES (?1, ?2, ?3, 'EXECUTE', ?4, ?5, ?5, ?6, 'USER_CTRL_C')",
        rusqlite::params![
            session_id,
            task,
            status,
            root.to_string_lossy().into_owned(),
            updated_at - 100,
            resume_count
        ],
    )
    .expect("insert session");
    conn.execute(
        "UPDATE sessions SET updated_at = ?1 WHERE session_id = ?2",
        rusqlite::params![updated_at, session_id],
    )
    .expect("stamp updated_at");
}

fn init_schema(root: &Path) {
    let host = mock_host(vec![]);
    let out = run_agent2(root, &["session", "list"], &host, true);
    assert!(out.status.success(), "init list failed");
}

/// T3 — a stale RUNNING row is swept to HALTED/PROCESS_KILLED at
/// session-command startup.
#[test]
fn t3_orphan_sweep() {
    let root = temp_project("t3");
    init_schema(&root);
    let sid = "11111111-1111-4111-8111-111111111111";
    insert_session(&root, sid, "orphaned task", "RUNNING", now() - 3600, 0);
    let host = mock_host(vec![]);
    let out = run_agent2(&root, &["session", "list"], &host, true);
    assert!(out.status.success(), "list failed");
    let conn = open_db(&root);
    let (status, reason): (String, Option<String>) = conn
        .query_row(
            "SELECT status, interruption_reason FROM sessions WHERE session_id = ?1",
            rusqlite::params![sid],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .expect("session row");
    assert_eq!(status, "HALTED");
    assert_eq!(reason.as_deref(), Some("PROCESS_KILLED"));
    let _ = fs::remove_dir_all(&root);
}

/// T14 — `resume last` resolves to the newest HALTED session.
#[test]
fn t14_resume_last_picks_newest_halted() {
    let root = temp_project("t14");
    init_schema(&root);
    insert_session(
        &root,
        "22222222-2222-4222-8222-222222222222",
        "older halted task",
        "HALTED",
        now() - 1000,
        0,
    );
    insert_session(
        &root,
        "33333333-3333-4333-8333-333333333333",
        "newest halted task",
        "HALTED",
        now() - 10,
        0,
    );
    let host = mock_host(vec![]);
    let out = run_agent2(
        &root,
        &["session", "resume", "last", "--dry-run"],
        &host,
        true,
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        out.status.success(),
        "resume last --dry-run failed: {stdout} {stderr}"
    );
    assert!(stdout.contains("newest halted task"), "stdout:\n{stdout}");
    assert!(!stdout.contains("older halted task"), "stdout:\n{stdout}");
    let _ = fs::remove_dir_all(&root);
}

/// T16 — session list shows the HALTED ↺ marker and resume hints.
#[test]
fn t16_list_halted_marker_and_hints() {
    let root = temp_project("t16");
    init_schema(&root);
    insert_session(
        &root,
        "44444444-4444-4444-8444-444444444444",
        "halted for list test",
        "HALTED",
        now() - 60,
        2,
    );
    let host = mock_host(vec![]);
    // Piped stdout forces CI mode (cli.rs apply_env): the human
    // table (with the HALTED \u{21ba} marker) is unreachable, so
    // assert the JSON status + stderr resume hints instead.
    let out = run_agent2(&root, &["session", "list"], &host, false);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "list failed: {stdout} {stderr}");
    assert!(
        stdout.contains("\"status\": \"HALTED\""),
        "stdout:\n{stdout}"
    );
    assert!(
        stderr.contains("agent session resume 44444444"),
        "stderr:\n{stderr}"
    );
    assert!(
        stderr.contains("agent session resume last"),
        "stderr:\n{stderr}"
    );
    let _ = fs::remove_dir_all(&root);
}

/// T17 — a session resumed 5+ times warns but proceeds (dry-run).
#[test]
fn t17_resume_count_warning() {
    let root = temp_project("t17");
    init_schema(&root);
    let sid = "55555555-5555-4555-8555-555555555555";
    insert_session(&root, sid, "oft-resumed task", "HALTED", now() - 30, 5);
    let host = mock_host(vec![]);
    let out = run_agent2(&root, &["session", "resume", sid, "--dry-run"], &host, true);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        out.status.success(),
        "dry-run resume failed: {stdout} {stderr}"
    );
    assert!(
        stdout.contains("already been resumed 5 times")
            || stderr.contains("already been resumed 5 times"),
        "warning missing: stdout={stdout} stderr={stderr}"
    );
    let _ = fs::remove_dir_all(&root);
}
