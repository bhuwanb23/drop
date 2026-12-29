//! Sub-phase 3.8 CLI resume e2e test (T15): kill-interruption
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

fn tool_chunk(name: &str, arguments: serde_json::Value) -> String {
    json!({"model": CHAT_MODEL, "message": {"role": "assistant", "content": "", "tool_calls": [{"function": {"name": name, "arguments": arguments}}]}, "done": false})
        .to_string()
}

fn finish_line() -> String {
    json!({"model": CHAT_MODEL, "message": {"role": "assistant", "content": ""}, "done": true, "done_reason": "stop", "prompt_eval_count": 10, "eval_count": 5})
        .to_string()
}

fn envelope(content: &str) -> String {
    json!({"model": CHAT_MODEL, "message": {"role": "assistant", "content": content}, "done": true, "prompt_eval_count": 100, "eval_count": 50})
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

/// T15 — true interruption e2e: a real `agent run` child is
/// killed (SIGKILL) right after its EXECUTE edit lands; the
/// stale RUNNING row is backdated so the orphan sweep marks it
/// HALTED/PROCESS_KILLED, and `session resume last` then
/// completes the work (tests pass, node completes, VERIFY
/// accepts) with the first process's edit in place.
#[test]
fn t15_kill_then_resume_completes() {
    let root = temp_project("t15");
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
    let run_script = vec![
        body(&[text_chunk(taskplan), finish_line()]),
        envelope(&plan.to_string()),
        body(&[
            tool_chunk(
                "edit_file",
                json!({"path": "src/module0.rs", "old_text": "a", "new_text": "b"}),
            ),
            finish_line(),
        ]),
        body(&[
            tool_chunk("run_tests", json!({"scope": "file"})),
            finish_line(),
        ]),
        body(&[text_chunk("edit and tests done"), finish_line()]),
        body(&[
            tool_chunk("task_complete", json!({"summary": "verified"})),
            finish_line(),
        ]),
    ];
    let host1 = mock_host(run_script);
    let mut child = Command::new(env!("CARGO_BIN_EXE_agent"))
        .current_dir(&root)
        .env("AGENT_OLLAMA_HOST", &host1)
        .args(["--ci", "--no-color", "run", "resume e2e task"])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("spawn agent run");
    // Wait until the EXECUTE edit lands, then kill mid-flight.
    let module0 = root.join("src/module0.rs");
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
    loop {
        let edited = fs::read_to_string(&module0).is_ok_and(|c| c == "b\n");
        if edited {
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "edit never landed; child status: {:?}",
            child.try_wait().expect("child status")
        );
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    std::thread::sleep(std::time::Duration::from_millis(300));
    child.kill().expect("kill child");
    let _ = child.wait();

    let conn = open_db(&root);
    let sid: String = conn
        .query_row(
            "SELECT session_id FROM sessions ORDER BY rowid DESC LIMIT 1",
            [],
            |r| r.get(0),
        )
        .expect("killed session row");
    let status: String = conn
        .query_row(
            "SELECT status FROM sessions WHERE session_id = ?1",
            rusqlite::params![sid],
            |r| r.get(0),
        )
        .expect("killed status");
    assert_eq!(status, "RUNNING", "killed run must look orphaned");
    // Backdate updated_at so the orphan sweep (>60s stale) fires.
    conn.execute(
        "UPDATE sessions SET updated_at = ?1 WHERE session_id = ?2",
        rusqlite::params![now() - 3600, sid],
    )
    .expect("backdate updated_at");
    drop(conn);

    // Resume: EXECUTE tests → text (node completes) → VERIFY tc.
    let resume_script = vec![
        body(&[
            tool_chunk("run_tests", json!({"scope": "file"})),
            finish_line(),
        ]),
        body(&[text_chunk("tests done"), finish_line()]),
        body(&[
            tool_chunk("task_complete", json!({"summary": "resumed and verified"})),
            finish_line(),
        ]),
    ];
    let host2 = mock_host(resume_script);
    let out = run_agent2(
        &root,
        &["session", "resume", "last", "--force"],
        &host2,
        true,
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        out.status.success(),
        "resume failed (code={:?}): {stdout} {stderr}",
        out.status.code()
    );
    let conn = open_db(&root);
    let (status, resume_count, reason): (String, i64, Option<String>) = conn
        .query_row(
            "SELECT status, resume_count, interruption_reason FROM sessions WHERE session_id = ?1",
            rusqlite::params![sid],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .expect("session row after resume");
    assert_eq!(status, "COMPLETED");
    assert_eq!(resume_count, 1);
    assert_eq!(reason.as_deref(), Some("PROCESS_KILLED"));
    assert_eq!(
        fs::read_to_string(root.join("src/module0.rs")).expect("read fixture"),
        "b\n",
        "first process's edit must survive"
    );
    let _ = fs::remove_dir_all(&root);
}
