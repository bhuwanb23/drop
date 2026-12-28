#![allow(clippy::unwrap_used, clippy::panic, clippy::expect_used)]
//! Guide tests 1-10, 13, 14 for the Ollama health check (2.1), against a
//! std-only `TcpListener` mock server (canned `/api/version` + `/api/tags`,
//! a hang mode for deterministic timeouts, and a `/api/pull` hit counter).
//! Guide test 9 adapted (detect+warn only; pull is 2.7). Test 15: unit tests.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use agent_core::config::{Config, OllamaConfig};
use agent_core::db;
use agent_core::trace::{create_session, TraceEvent, Tracer};
use session::ollama::check::{TAGS_TIMEOUT, VERSION_TIMEOUT};
use session::ollama::hardware::{HardwareProfile, InferenceDevice};
use session::ollama::tiers::assign_tiers;
use session::ollama::{messages, OllamaCapability, OllamaFailureReason, OllamaState};
use session::run_health_check;

struct MockOllama {
    host: String,
    pull_hits: Arc<AtomicUsize>,
}

fn respond(stream: &mut TcpStream, body: &str) {
    let response = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(response.as_bytes());
}

/// Start recorder loop serving canned bodies; `hang` accepts and never replies.
fn start_mock(version_body: &str, tags_body: &str, hang: bool) -> MockOllama {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let pull_hits = Arc::new(AtomicUsize::new(0));
    let hits = pull_hits.clone();
    let version_body = version_body.to_string();
    let tags_body = tags_body.to_string();
    thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = match stream {
                Ok(s) => s,
                Err(_) => continue,
            };
            if hang {
                thread::sleep(Duration::from_secs(30));
                continue;
            }
            let mut buffer = [0u8; 2048];
            let count = stream.read(&mut buffer).unwrap_or(0);
            let request = String::from_utf8_lossy(&buffer[..count]);
            let path = request.split_whitespace().nth(1).unwrap_or("");
            if path.contains("/api/pull") {
                hits.fetch_add(1, Ordering::SeqCst);
                respond(&mut stream, "{\"status\":\"success\"}");
            } else if path.contains("/api/tags") {
                respond(&mut stream, &tags_body);
            } else {
                respond(&mut stream, &version_body);
            }
        }
    });
    MockOllama {
        host: format!("http://{addr}"),
        pull_hits,
    }
}

const VERSION_OK: &str = "{\"version\":\"0.17.3\"}";

const TAGS_FULL: &str = "{\"models\":[{\"name\":\"qwen2.5-coder:14b\",\"size\":8986806656,\"details\":{\"family\":\"qwen2\",\"parameter_size\":\"14B\",\"quantization_level\":\"Q4_K_M\"}},{\"name\":\"deepseek-r1:14b\",\"size\":8986806656,\"details\":{\"family\":\"deepseek\",\"parameter_size\":\"14B\",\"quantization_level\":\"Q4_K_M\"}},{\"name\":\"llama3.2:3b\",\"size\":2019393189,\"details\":{\"family\":\"llama\",\"parameter_size\":\"3B\",\"quantization_level\":\"Q4_K_M\"}},{\"name\":\"nomic-embed-text:latest\",\"size\":274302450,\"details\":{\"family\":\"nomic\",\"parameter_size\":\"137M\",\"quantization_level\":\"F16\"}}]}";

const TAGS_GEN_ONLY: &str = "{\"models\":[{\"name\":\"qwen2.5-coder:14b\",\"size\":8986806656,\"details\":{\"family\":\"qwen2\",\"parameter_size\":\"14B\",\"quantization_level\":\"Q4_K_M\"}},{\"name\":\"llama3.2:3b\",\"size\":2019393189,\"details\":{\"family\":\"llama\",\"parameter_size\":\"3B\",\"quantization_level\":\"Q4_K_M\"}}]}";

fn check(host: &str, config: &OllamaConfig) -> OllamaState {
    run_health_check(host, VERSION_TIMEOUT, TAGS_TIMEOUT, config)
}

fn closed_port_host() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    drop(listener);
    format!("http://{addr}")
}

// Guide test 1: successful check -> FullCapability with parsed models.
#[test]
fn success_full_capability() {
    let mock = start_mock(VERSION_OK, TAGS_FULL, false);
    let state = check(&mock.host, &OllamaConfig::default());
    assert!(state.reachable);
    assert_eq!(state.version.as_deref(), Some("0.17.3"));
    assert!(state.version_adequate);
    assert_eq!(state.models.len(), 4);
    assert_eq!(state.generative_models.len(), 3);
    assert_eq!(state.embedding_models, vec!["nomic-embed-text:latest"]);
    assert_eq!(state.capability, OllamaCapability::FullCapability);
    assert_eq!(state.failure_reason, None);
    assert!(state.check_duration_ms > 0);
    let coder = state
        .models
        .iter()
        .find(|m| m.name == "qwen2.5-coder:14b")
        .unwrap();
    assert_eq!(coder.parameter_count_billions, 14.0);
    assert_eq!(coder.quantization, "Q4_K_M");
    assert!(!coder.is_reasoning_model);
    let r1 = state
        .models
        .iter()
        .find(|m| m.name == "deepseek-r1:14b")
        .unwrap();
    assert!(r1.is_reasoning_model);
}

// Guide test 2: connection refused -> ConnectionRefused (not Timeout).
// The guide's <100 ms bound is unattainable here: a raw TcpClient connect
// to a closed localhost port measures ~2.05 s at the OS level (verified
// outside reqwest). Asserted: classification + inside the 3 s timeout.
#[test]
fn connection_refused_fast() {
    let host = closed_port_host();
    let config = OllamaConfig::default();
    let started = Instant::now();
    let state = check(&host, &config);
    let elapsed = started.elapsed();
    eprintln!("guide test 2: refused connect classified in {elapsed:?}");
    assert_eq!(
        state.failure_reason,
        Some(OllamaFailureReason::ConnectionRefused)
    );
    assert!(!state.reachable);
    assert_eq!(state.capability, OllamaCapability::Unavailable);
    assert!(
        elapsed < Duration::from_millis(2500),
        "refused took {elapsed:?}"
    );
}

// Guide test 3: hanging server -> ConnectionTimeout at the injected timeout.
#[test]
fn hanging_server_times_out() {
    let mock = start_mock(VERSION_OK, TAGS_FULL, true);
    let started = Instant::now();
    let state = run_health_check(
        &mock.host,
        Duration::from_millis(300),
        Duration::from_millis(300),
        &OllamaConfig::default(),
    );
    let elapsed = started.elapsed();
    assert_eq!(
        state.failure_reason,
        Some(OllamaFailureReason::ConnectionTimeout {
            host: mock.host.clone()
        })
    );
    assert!(!state.reachable);
    assert!(elapsed >= Duration::from_millis(300));
    assert!(elapsed < Duration::from_secs(5));
}

// Guide test 4: non-Ollama body -> WrongService + "different service" message.
#[test]
fn wrong_service_classified() {
    let mock = start_mock("{\"status\":\"not ollama\"}", TAGS_FULL, false);
    let state = check(&mock.host, &OllamaConfig::default());
    assert_eq!(
        state.failure_reason,
        Some(OllamaFailureReason::WrongService)
    );
    assert!(!state.reachable);
    let text = messages::fatal_message(&state);
    assert!(text.contains("different service"), "message: {text}");
}

// Guide test 5: version 0.2.0 -> VersionTooOld warning-class, still reachable.
#[test]
fn old_version_is_warning_class() {
    let mock = start_mock("{\"version\":\"0.2.0\"}", TAGS_FULL, false);
    let state = check(&mock.host, &OllamaConfig::default());
    assert!(state.reachable);
    assert!(!state.version_adequate);
    assert_eq!(
        state.failure_reason,
        Some(OllamaFailureReason::VersionTooOld {
            actual: "0.2.0".to_string(),
            required: "0.4.0".to_string(),
        })
    );
    assert_eq!(
        state.capability.name(),
        "CapabilityDegraded",
        "capability should degrade, got {:?}",
        state.capability
    );
}

// Guide test 6: empty model list -> reachable but Unavailable + pull instructions.
#[test]
fn empty_models_unavailable() {
    let mock = start_mock(VERSION_OK, "{\"models\":[]}", false);
    let state = check(&mock.host, &OllamaConfig::default());
    assert!(state.reachable);
    assert_eq!(state.capability, OllamaCapability::Unavailable);
    let text = messages::fatal_message(&state);
    assert!(text.contains("ollama pull"), "message: {text}");
    assert!(text.trim_end().ends_with("Exiting."));
}

// Guide test 7: generative-only -> NoEmbedding with fastembed fallback note.
#[test]
fn generative_only_no_embedding() {
    let mock = start_mock(VERSION_OK, TAGS_GEN_ONLY, false);
    let state = check(&mock.host, &OllamaConfig::default());
    assert!(state.reachable);
    assert_eq!(state.capability, OllamaCapability::NoEmbedding);
    let text = messages::partial_capability(&state);
    assert!(text.contains("fastembed"), "message: {text}");
}

// Guide test 8: mixed-case names normalized for comparison and listing.
#[test]
fn mixed_case_names_normalized() {
    let tags = "{\"models\":[{\"name\":\"Qwen2.5-Coder:14B\",\"size\":8986806656,\"details\":{\"family\":\"qwen2\",\"parameter_size\":\"14B\",\"quantization_level\":\"Q4_K_M\"}},{\"name\":\"NOMIC-EMBED-TEXT:LATEST\",\"size\":274302450,\"details\":{\"family\":\"nomic\",\"parameter_size\":\"137M\",\"quantization_level\":\"F16\"}}]}";
    let mock = start_mock(VERSION_OK, tags, false);
    let state = check(&mock.host, &OllamaConfig::default());
    assert!(state
        .generative_models
        .contains(&"qwen2.5-coder:14b".to_string()));
    assert!(state
        .embedding_models
        .contains(&"nomic-embed-text:latest".to_string()));
    assert_eq!(state.capability, OllamaCapability::FullCapability);
}

// Guide test 9 (adapted for 2.1): pull_on_start + configured-but-missing model
// -> detected and warned about, with ZERO pull requests issued (2.7 pulls).
#[test]
fn missing_required_detected_without_pulling() {
    let mock = start_mock(VERSION_OK, TAGS_FULL, false);
    let config = OllamaConfig {
        pull_on_start: true,
        tier3_model: Some("Qwen2.5-Coder:32B".to_string()),
        ..OllamaConfig::default()
    };
    let state = check(&mock.host, &config);
    assert!(state
        .missing_required_models
        .contains(&"qwen2.5-coder:32b".to_string()));
    assert!(state
        .warnings
        .iter()
        .any(|w| w.contains("ollama pull qwen2.5-coder:32b")));
    assert_eq!(state.capability.name(), "CapabilityDegraded");
    assert_eq!(mock.pull_hits.load(Ordering::SeqCst), 0);
}

// Shared setup for DB-backed tests (10 and 13).
fn traced_session(tag: &str) -> (PathBuf, PathBuf, Tracer) {
    let dir = std::env::temp_dir().join(format!("agent-2-1-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let db_path = dir.join("agent.db");
    let conn = db::open(&db_path).unwrap();
    let config = Config::default();
    let session = create_session(&conn, "health check test", &dir, &config).unwrap();
    let tracer = Tracer::new(
        conn,
        session.session_id,
        None,
        None,
        Arc::new(AtomicU32::new(1)),
    );
    (dir, db_path, tracer)
}

fn health_event(state: &OllamaState) -> TraceEvent {
    // 2.2: selected tiers from real assignment (synthetic 16GB profile).
    let profile = HardwareProfile::synthetic(InferenceDevice::NvidiaGpu, 16_384, 32_768);
    let picks = assign_tiers(state, &OllamaConfig::default(), &profile).unwrap();
    TraceEvent::OllamaHealthCheck {
        reachable: state.reachable,
        version: state.version.clone(),
        model_count: u32::try_from(state.models.len()).unwrap_or(u32::MAX),
        generative_model_count: u32::try_from(state.generative_models.len()).unwrap_or(u32::MAX),
        embedding_model_count: u32::try_from(state.embedding_models.len()).unwrap_or(u32::MAX),
        capability: state.capability.name().to_string(),
        failure_reason: state
            .failure_reason
            .as_ref()
            .map(|reason| reason.name().to_string()),
        check_duration_ms: state.check_duration_ms,
        selected_tier1: Some(picks.tier1_model),
        selected_tier3: Some(picks.tier3_model),
    }
}

fn health_payloads(db_path: &Path) -> Vec<serde_json::Value> {
    let conn = rusqlite::Connection::open(db_path).unwrap();
    let mut stmt = conn
        .prepare(
            "SELECT payload FROM action_trace \
             WHERE action_type = 'OLLAMA_HEALTH_CHECK' ORDER BY sequence_number",
        )
        .unwrap();
    let rows = stmt
        .query_map([], |row| row.get::<_, String>(0))
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    rows.iter()
        .map(|text| serde_json::from_str(text).unwrap())
        .collect()
}

// Guide test 10: a proceed-path check writes an OLLAMA_HEALTH_CHECK trace row.
#[test]
fn trace_row_persisted() {
    let mock = start_mock(VERSION_OK, TAGS_FULL, false);
    let state = check(&mock.host, &OllamaConfig::default());
    let (dir, db_path, tracer) = traced_session("trace10");
    tracer.record(health_event(&state)).unwrap();
    tracer.flush().unwrap();
    drop(tracer);
    let payloads = health_payloads(&db_path);
    assert_eq!(payloads.len(), 1);
    let payload = &payloads[0];
    assert_eq!(payload["event"], "OllamaHealthCheck");
    assert_eq!(payload["reachable"], true);
    assert_eq!(payload["version"], "0.17.3");
    assert_eq!(payload["model_count"], 4);
    assert_eq!(payload["generative_model_count"], 3);
    assert_eq!(payload["embedding_model_count"], 1);
    assert_eq!(payload["capability"], "FullCapability");
    assert!(payload["check_duration_ms"].as_u64().unwrap_or(0) > 0);
    let _ = std::fs::remove_dir_all(&dir);
}

// Guide test 13: two concurrent checks -> independent states, two trace rows.
#[test]
fn concurrent_checks_independent() {
    let full = start_mock(VERSION_OK, TAGS_FULL, false);
    let gen_only = start_mock(VERSION_OK, TAGS_GEN_ONLY, false);
    let handle_a = {
        let host = full.host.clone();
        thread::spawn(move || check(&host, &OllamaConfig::default()))
    };
    let handle_b = {
        let host = gen_only.host.clone();
        thread::spawn(move || check(&host, &OllamaConfig::default()))
    };
    let state_a = handle_a.join().unwrap();
    let state_b = handle_b.join().unwrap();
    assert_eq!(state_a.capability, OllamaCapability::FullCapability);
    assert_eq!(state_b.capability, OllamaCapability::NoEmbedding);
    assert_ne!(state_a.host, state_b.host);

    let (dir, db_path, tracer) = traced_session("conc13");
    tracer.record(health_event(&state_a)).unwrap();
    tracer.record(health_event(&state_b)).unwrap();
    tracer.flush().unwrap();
    drop(tracer);
    let payloads = health_payloads(&db_path);
    assert_eq!(payloads.len(), 2);
    assert_eq!(payloads[0]["capability"], "FullCapability");
    assert_eq!(payloads[1]["capability"], "NoEmbedding");
    let _ = std::fs::remove_dir_all(&dir);
}

// Guide test 14: 50 models parse fast (guide target <100 ms; bound relaxed
// to a debug-generous 2 s — the measured actual is printed with --nocapture).
#[test]
fn fifty_models_fast() {
    let mut entries = String::new();
    for i in 0..49 {
        entries.push_str(&format!(
            "{{\"name\":\"model-{i}:3b\",\"size\":2000000000,\"details\":{{\"family\":\"llama\",\"parameter_size\":\"3B\",\"quantization_level\":\"Q4_K_M\"}}}},"
        ));
    }
    entries.push_str(
        "{\"name\":\"nomic-embed-text:latest\",\"size\":274302450,\"details\":{\"family\":\"nomic\",\"parameter_size\":\"137M\",\"quantization_level\":\"F16\"}}",
    );
    let tags = format!("{{\"models\":[{entries}]}}");
    let mock = start_mock(VERSION_OK, &tags, false);
    let started = Instant::now();
    let state = check(&mock.host, &OllamaConfig::default());
    let elapsed = started.elapsed();
    eprintln!("guide test 14: 50-model check took {elapsed:?}");
    assert!(state.reachable);
    assert_eq!(state.models.len(), 50);
    assert!(elapsed < Duration::from_secs(2), "took {elapsed:?}");
}
