#![allow(clippy::unwrap_used, clippy::panic, clippy::expect_used, dead_code)]
//! Shared mock-Ollama server + LLMClient builders for sub-phase 2.3 tests.
//!
//! The mock binds a tokio `TcpListener` on loopback, serves scripted
//! actions per request index (keep-alive aware), and records requests and
//! connection-accept timestamps for assertions.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use agent_core::config::Config;
use agent_core::trace::Tracer;
use agent_core::types::{BudgetState, BudgetTracker, Phase, SessionId};
use serde_json::{json, Value};
use session::ollama::hardware::{HardwareProfile, InferenceDevice};
use session::ollama::llm::{ChatMessage, LLMClient, ModelRequest, TokenSinks};
use session::ollama::tiers::{
    EmbeddingModelSelection, TierAssignment, TierDetectionMethod, TierQuality,
};
use session::ollama::{OllamaCapability, OllamaModel, OllamaState};
pub mod orient_harness;
pub mod sim_support;
pub mod tool_fakes;
pub mod tool_fixture;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

/// One scripted response behavior for the request at this index.
#[derive(Clone)]
pub enum MockAction {
    /// 200 with NDJSON lines written as HTTP chunks (optional per-chunk delay).
    Ndjson {
        lines: Vec<String>,
        chunk_delay_ms: u64,
    },
    /// Non-success HTTP status with a plain-text body.
    HttpStatus { status: u16, body: String },
    /// Accept the connection, read the request, then drop without responding.
    Drop,
}

/// A request exactly as received (head parsed, body decoded as UTF-8 lossy).
#[derive(Clone)]
pub struct RecordedRequest {
    pub method: String,
    pub path: String,
    pub body: String,
    #[allow(dead_code)]
    pub at: Instant,
}

pub struct MockServer {
    addr: String,
    actions: Arc<Vec<MockAction>>,
    counter: Arc<AtomicUsize>,
    requests: Arc<Mutex<Vec<RecordedRequest>>>,
    accepts: Arc<Mutex<Vec<Instant>>>,
}

impl MockServer {
    pub async fn spawn(actions: Vec<MockAction>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = Self {
            addr: format!("http://127.0.0.1:{port}"),
            actions: Arc::new(actions),
            counter: Arc::new(AtomicUsize::new(0)),
            requests: Arc::new(Mutex::new(Vec::new())),
            accepts: Arc::new(Mutex::new(Vec::new())),
        };
        let accepts = server.accepts.clone();
        let requests = server.requests.clone();
        let counter = server.counter.clone();
        let actions = server.actions.clone();
        tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else {
                    break;
                };
                accepts.lock().unwrap().push(Instant::now());
                let requests = requests.clone();
                let counter = counter.clone();
                let actions = actions.clone();
                tokio::spawn(async move {
                    handle_conn(&mut socket, &requests, &counter, &actions).await;
                });
            }
        });
        server
    }

    pub fn addr(&self) -> &str {
        &self.addr
    }

    pub fn recorded(&self) -> Vec<RecordedRequest> {
        self.requests.lock().unwrap().clone()
    }

    pub fn request_bodies(&self) -> Vec<Value> {
        self.recorded()
            .iter()
            .map(|r| serde_json::from_str(&r.body).unwrap())
            .collect()
    }

    pub fn accept_times(&self) -> Vec<Instant> {
        self.accepts.lock().unwrap().clone()
    }
}

async fn handle_conn(
    socket: &mut tokio::net::TcpStream,
    requests: &Arc<Mutex<Vec<RecordedRequest>>>,
    counter: &Arc<AtomicUsize>,
    actions: &Arc<Vec<MockAction>>,
) {
    let mut buffer: Vec<u8> = Vec::new();
    loop {
        let parsed = loop {
            if let Some(parsed) = try_parse(&buffer) {
                break parsed;
            }
            let mut chunk = [0u8; 8192];
            match socket.read(&mut chunk).await {
                Ok(0) | Err(_) => return,
                Ok(n) => buffer.extend_from_slice(&chunk[..n]),
            }
        };
        let (method, path, body, consumed) = parsed;
        buffer.drain(..consumed);
        let index = counter.fetch_add(1, Ordering::SeqCst);
        requests.lock().unwrap().push(RecordedRequest {
            method,
            path,
            body,
            at: Instant::now(),
        });
        let Some(action) = actions.get(index).or_else(|| actions.last()).cloned() else {
            return;
        };
        match action {
            MockAction::Drop => {
                let _ = socket.shutdown().await;
                return;
            }
            MockAction::HttpStatus { status, body } => {
                let response = format!(
                    "HTTP/1.1 {status} Error\r\ncontent-length: {}\r\ncontent-type: text/plain\r\n\r\n{body}",
                    body.len()
                );
                if socket.write_all(response.as_bytes()).await.is_err() {
                    return;
                }
                let _ = socket.flush().await;
            }
            MockAction::Ndjson {
                lines,
                chunk_delay_ms,
            } => {
                let head = "HTTP/1.1 200 OK\r\ncontent-type: application/x-ndjson\r\ntransfer-encoding: chunked\r\n\r\n";
                if socket.write_all(head.as_bytes()).await.is_err() {
                    return;
                }
                for line in &lines {
                    if chunk_delay_ms > 0 {
                        tokio::time::sleep(Duration::from_millis(chunk_delay_ms)).await;
                    }
                    let payload = format!("{line}\n");
                    let frame = format!("{:x}\r\n{payload}\r\n", payload.len());
                    if socket.write_all(frame.as_bytes()).await.is_err() {
                        return;
                    }
                    let _ = socket.flush().await;
                }
                if socket.write_all(b"0\r\n\r\n").await.is_err() {
                    return;
                }
                let _ = socket.flush().await;
            }
        }
    }
}

fn try_parse(buffer: &[u8]) -> Option<(String, String, String, usize)> {
    let text = String::from_utf8_lossy(buffer);
    let header_end = text.find("\r\n\r\n")?;
    let headers = &text[..header_end];
    let mut lines = headers.lines();
    let first = lines.next()?;
    let mut parts = first.split_whitespace();
    let method = parts.next()?.to_string();
    let path = parts.next()?.to_string();
    let mut content_length = 0usize;
    for line in lines {
        if let Some((name, value)) = line.split_once(':') {
            if name.trim().eq_ignore_ascii_case("content-length") {
                content_length = value.trim().parse().ok()?;
            }
        }
    }
    let total = header_end + 4 + content_length;
    if buffer.len() < total {
        return None;
    }
    let body = String::from_utf8_lossy(&buffer[header_end + 4..total]).to_string();
    Some((method, path, body, total))
}

// ─── NDJSON line builders ────────────────────────────────────────────────────

pub fn text_chunk(model: &str, content: &str) -> String {
    json!({
        "model": model,
        "message": {"role": "assistant", "content": content},
        "done": false,
    })
    .to_string()
}

pub fn tool_chunk(model: &str, name: &str, arguments: Value) -> String {
    json!({
        "model": model,
        "message": {"role": "assistant", "content": "", "tool_calls": [
            {"function": {"name": name, "arguments": arguments}}
        ]},
        "done": false,
    })
    .to_string()
}

pub fn finish_line(model: &str, prompt_tokens: u64, completion_tokens: u64) -> String {
    json!({
        "model": model,
        "message": {"role": "assistant", "content": ""},
        "done": true,
        "done_reason": "stop",
        "prompt_eval_count": prompt_tokens,
        "eval_count": completion_tokens,
    })
    .to_string()
}

// ─── Client builders ─────────────────────────────────────────────────────────

pub fn test_config() -> Config {
    agent_core::config::parse_str("").unwrap()
}

fn embedding_model() -> OllamaModel {
    OllamaModel {
        name: "nomic-embed-text:latest".to_string(),
        family: "nomic".to_string(),
        parameter_count_billions: 0.137,
        quantization: "F16".to_string(),
        size_bytes: 274_302_450,
        is_embedding_model: true,
        is_reasoning_model: false,
    }
}

pub fn test_state(host: &str, version: &str) -> OllamaState {
    OllamaState {
        reachable: true,
        version: Some(version.to_string()),
        version_adequate: true,
        host: host.to_string(),
        models: vec![embedding_model()],
        embedding_models: vec!["nomic-embed-text:latest".to_string()],
        generative_models: Vec::new(),
        capability: OllamaCapability::FullCapability,
        failure_reason: None,
        check_duration_ms: 1,
        missing_required_models: Vec::new(),
        warnings: Vec::new(),
    }
}

pub fn test_assignment() -> TierAssignment {
    TierAssignment {
        tier1_model: "test-model-t1:latest".to_string(),
        tier2_model: "test-model-t2:latest".to_string(),
        tier3_model: "test-model-t3:latest".to_string(),
        reasoning_model: None,
        embedding_model: EmbeddingModelSelection::Ollama("nomic-embed-text:latest".to_string()),
        hardware_profile: HardwareProfile::synthetic(InferenceDevice::Cpu, 0, 16384),
        detection_method: TierDetectionMethod::AutoDetected,
        tier_quality: TierQuality::Optimal,
        usable: true,
        same_model_all_tiers: false,
        warnings: Vec::new(),
        context_window_tier1: 131072,
        context_window_tier3: 131072,
    }
}

pub fn test_budget(task_budget: u32) -> Arc<Mutex<BudgetTracker>> {
    Arc::new(Mutex::new(BudgetTracker {
        task_budget,
        tokens_used: 0,
        current_state: BudgetState::Nominal,
        state_history: Vec::new(),
        circuit_breaker: Default::default(),
    }))
}

pub fn test_tracer() -> Arc<Tracer> {
    Arc::new(Tracer::in_memory(SessionId::new(), None, None).unwrap())
}

pub fn build_client(
    host: &str,
    version: &str,
    config: &Config,
    budget: Arc<Mutex<BudgetTracker>>,
    tracer: Arc<Tracer>,
    sinks: TokenSinks,
) -> Arc<LLMClient> {
    let state = test_state(host, version);
    let assignment = test_assignment();
    Arc::new(LLMClient::new(
        &state,
        &assignment,
        config,
        budget,
        tracer,
        sinks,
    ))
}

pub fn simple_request(phase: Phase, text: &str) -> ModelRequest {
    ModelRequest::new(phase, vec![ChatMessage::user(text)])
}
