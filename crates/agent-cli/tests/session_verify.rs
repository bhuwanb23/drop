//! Sub-phase 3.7: a run whose VERIFY completion attempts keep
//! failing the DDE halts (exit code 3). Evidence/show coverage
//! lives in session_lifecycle.rs.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::thread;

use serde_json::json;

const CHAT_MODEL: &str = "qwen2.5-coder:14b";

fn temp_project(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("agent-it-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join(".git")).expect("create temp project");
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

/// Mock Ollama whose scripted cycle never satisfies the DDE at
/// VERIFY (no test run), so task_complete is rejected twice and
/// the run halts.
fn mock_ollama_host_halt() -> String {
    fn respond(stream: &mut TcpStream, body: &str) {
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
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
                    "{\"models\":[{\"name\":\"qwen2.5-coder:14b\",\"size\":8986806656,\"details\":{\"family\":\"qwen2\",\"parameter_size\":\"14B\",\"quantization_level\":\"F16\"}},{\"name\":\"nomic-embed-text:latest\",\"size\":274302450,\"details\":{\"family\":\"nomic\",\"parameter_size\":\"137M\",\"quantization_level\":\"F16\"}}]}",
                );
            } else if request.contains("/api/chat") {
                let idx = chat_index.fetch_add(1, Ordering::SeqCst);
                respond(&mut stream, &chat_response_halt(idx));
            } else {
                respond(&mut stream, "{\"version\":\"0.17.3\"}");
            }
        }
    });
    format!("http://{addr}")
}

fn chat_response_halt(index: usize) -> String {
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
        // EXECUTE -> VERIFY (edit-only node completion), then
        // task_complete attempts that the DDE gate rejects
        // (TESTS_PASS: run_tests never called) with EXECUTE
        // re-entry text turns between VERIFY entries.
        3 => vec![text_chunk("edit done"), finish_line()],
        4 => vec![
            tool_chunk("task_complete", json!({"summary": "attempt one"})),
            finish_line(),
        ],
        5 => vec![text_chunk("re-entry work"), finish_line()],
        6 => vec![
            tool_chunk("task_complete", json!({"summary": "attempt two"})),
            finish_line(),
        ],
        _ => vec![text_chunk("still working"), finish_line()],
    };
    format!("{}\n", lines.join("\n"))
}

/// Sub-phase 3.7: a run whose VERIFY completion attempts keep
/// failing the DDE halts and exits with code 3.
#[test]
fn halted_run_exits_three() {
    let root = temp_project("halt");
    let out = Command::new(env!("CARGO_BIN_EXE_agent"))
        .current_dir(&root)
        .env("AGENT_OLLAMA_HOST", mock_ollama_host_halt())
        .args(["--ci", "--no-color", "run", "doomed task"])
        .output()
        .expect("run agent binary");
    assert_eq!(
        out.status.code(),
        Some(3),
        "halted run must exit 3; stdout:\n{}",
        String::from_utf8_lossy(&out.stdout)
    );
    let conn = rusqlite::Connection::open(root.join(".agent").join("agent.db")).expect("open db");
    let status: String = conn
        .query_row("SELECT status FROM sessions LIMIT 1", [], |r| r.get(0))
        .expect("session row");
    assert_eq!(status, "HALTED");
    let _ = fs::remove_dir_all(&root);
}
