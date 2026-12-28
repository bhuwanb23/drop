#![allow(clippy::unwrap_used, clippy::panic, clippy::expect_used)]
//! Guide tests 11, 12, 15 for `agent config check-ollama` (sub-phase 2.1),
//! driving the real binary against an in-process std `TcpListener` mock via
//! `CARGO_BIN_EXE_agent` + the `AGENT_OLLAMA_HOST` env override.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::thread;

const VERSION_OK: &str = "{\"version\":\"0.17.3\"}";

fn tags_full() -> String {
    "{\"models\":[\
{\"name\":\"qwen2.5-coder:14b\",\"size\":8986806656,\"details\":{\"family\":\"qwen2\",\"parameter_size\":\"14B\",\"quantization_level\":\"Q4_K_M\"}},\
{\"name\":\"llama3.2:3b\",\"size\":2019393189,\"details\":{\"family\":\"llama\",\"parameter_size\":\"3B\",\"quantization_level\":\"Q4_K_M\"}},\
{\"name\":\"nomic-embed-text:latest\",\"size\":274302450,\"details\":{\"family\":\"nomic\",\"parameter_size\":\"137M\",\"quantization_level\":\"F16\"}}\
]}"
        .to_string()
}

fn respond(stream: &mut TcpStream, body: &str) {
    let response = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(response.as_bytes());
}

/// Start a mock Ollama on an ephemeral port; returns its base host URL.
fn start_mock() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let tags = tags_full();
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
                respond(&mut stream, &tags);
            } else {
                respond(&mut stream, VERSION_OK);
            }
        }
    });
    format!("http://{addr}")
}

fn closed_port_host() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    drop(listener);
    format!("http://{addr}")
}

fn temp_root(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("agent-2-1-cli-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join(".git")).unwrap();
    dir
}

fn run_check_ollama(root: &Path, host: &str, json: bool) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_agent"));
    command
        .current_dir(root)
        .args(["--ci", "--no-color", "config", "check-ollama"])
        .env("AGENT_OLLAMA_HOST", host);
    if json {
        command.arg("--json");
    }
    command.output().expect("run agent binary")
}

// Guide test 11: human output has all sections; exit 0 when Ollama is up.
#[test]
fn human_output_sections_exit_zero() {
    let host = start_mock();
    let root = temp_root("human11");
    let output = run_check_ollama(&root, &host, false);
    assert!(output.status.success(), "exit: {:?}", output.status);
    let stdout = String::from_utf8_lossy(&output.stdout);
    for section in [
        "Connection",
        "Available Models",
        "Tier Assignment",
        "Hardware Assessment",
        "Capability Assessment",
    ] {
        assert!(stdout.contains(section), "missing {section}:\n{stdout}");
    }
    assert!(stdout.contains("reachable"), "stdout:\n{stdout}");
    assert!(stdout.contains("0.17.3"), "stdout:\n{stdout}");
    assert!(stdout.contains("qwen2.5-coder:14b"), "stdout:\n{stdout}");
    assert!(stdout.contains("FullCapability"), "stdout:\n{stdout}");
    // Sub-phase 2.2: real tier assignment + hardware sections.
    assert!(
        stdout.contains("Tier 1 (ORIENT/VERIFY)"),
        "stdout:\n{stdout}"
    );
    assert!(stdout.contains("Quality:"), "stdout:\n{stdout}");
    assert!(stdout.contains("Primary device:"), "stdout:\n{stdout}");
    assert!(stdout.contains("System RAM:"), "stdout:\n{stdout}");
    let _ = std::fs::remove_dir_all(&root);
}

// Guide test 12: --json emits the serialized OllamaState; exit 0 up / 1 down.
#[test]
fn json_output_and_exit_codes() {
    let host = start_mock();
    let root = temp_root("json12");
    let output = run_check_ollama(&root, &host, true);
    assert!(output.status.success(), "exit: {:?}", output.status);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let value: serde_json::Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(value["reachable"], true);
    assert_eq!(value["version"], "0.17.3");
    assert_eq!(value["capability"], "FullCapability");
    assert_eq!(value["models"].as_array().unwrap().len(), 3);

    let down_host = closed_port_host();
    let output = run_check_ollama(&root, &down_host, true);
    assert_eq!(output.status.code(), Some(1));
    let stdout = String::from_utf8_lossy(&output.stdout);
    let value: serde_json::Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(value["reachable"], false);
    let _ = std::fs::remove_dir_all(&root);
}

// Guide test 15: refused message quality — host, `ollama serve`, config key,
// ≤20 lines, terminates with "Exiting."; exit code 1.
#[test]
fn refused_message_quality() {
    let host = closed_port_host();
    let root = temp_root("refused15");
    let output = run_check_ollama(&root, &host, false);
    assert_eq!(output.status.code(), Some(1));
    let combined = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(combined.contains(&host), "output:\n{combined}");
    assert!(combined.contains("ollama serve"), "output:\n{combined}");
    assert!(combined.contains("host = "), "output:\n{combined}");
    let start = combined.find("✗ Cannot connect").unwrap();
    let message = &combined[start..];
    let message = &message[..message.find("Exiting.").unwrap() + "Exiting.".len()];
    assert!(
        message.lines().count() <= 20,
        "message has {} lines:\n{message}",
        message.lines().count()
    );
    assert!(message.trim_end().ends_with("Exiting."));
    let _ = std::fs::remove_dir_all(&root);
}

// Guide test 9 (CLI half): `agent run` with tier3_model pinned to an
// unpulled model exits 1 with the pull command and creates no session.
#[test]
fn run_override_missing_model_exits_one_no_session() {
    let host = start_mock();
    let root = temp_root("override9");
    std::fs::create_dir_all(root.join(".agent")).unwrap();
    std::fs::write(
        root.join(".agent/config.toml"),
        "[ollama]\ntier3_model = \"qwen2.5-coder:32b\"\n",
    )
    .unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_agent"))
        .current_dir(&root)
        .args(["--ci", "--no-color", "run", "override test"])
        .env("AGENT_OLLAMA_HOST", &host)
        .output()
        .expect("run agent binary");
    assert_eq!(output.status.code(), Some(1));
    let combined = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        combined.contains("ollama pull qwen2.5-coder:32b"),
        "output:\n{combined}"
    );
    let list = Command::new(env!("CARGO_BIN_EXE_agent"))
        .current_dir(&root)
        .args(["--ci", "--no-color", "session", "list"])
        .output()
        .expect("run agent binary");
    let rows: serde_json::Value = serde_json::from_slice(&list.stdout).unwrap();
    assert_eq!(rows.as_array().unwrap().len(), 0, "no session must exist");
    let _ = std::fs::remove_dir_all(&root);
}
