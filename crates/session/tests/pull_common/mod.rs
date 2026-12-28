#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::expect_used,
    clippy::type_complexity,
    dead_code
)]
//! Path-aware std mock Ollama + shared helpers for sub-phase 2.7 pull
//! tests: `/api/version`, stateful `/api/tags` (pulled models appear),
//! scripted NDJSON `/api/pull` streams with optional chunk delays,
//! per-model scripts, and hit counters. Threaded accept loop supports
//! the parallel embedding pull.

use std::collections::{HashMap, VecDeque};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use agent_core::config::OllamaConfig;
use session::ollama::hardware::{HardwareProfile, InferenceDevice};
use session::ollama::pull::executor::{PullOptions, PullStatus};

#[derive(Default)]
struct MockState {
    tags: Vec<String>,
    scripts: VecDeque<Vec<String>>,
    scripts_by_model: HashMap<String, Vec<String>>,
    delay_ms: u64,
    pull_hits: usize,
}

pub struct PullMock {
    pub url: String,
    state: Arc<Mutex<MockState>>,
}

fn default_success_script() -> Vec<String> {
    ok_script(1_000_000)
}

/// Six-line success stream for one layer of `total` bytes.
pub fn ok_script(total: u64) -> Vec<String> {
    let half = total / 2;
    vec![
        "{\"status\":\"pulling manifest\"}".to_string(),
        format!(
            "{{\"status\":\"pulling sha256:def\",\"digest\":\"sha256:def\",\"total\":{total},\"completed\":0}}"
        ),
        format!(
            "{{\"status\":\"pulling sha256:def\",\"digest\":\"sha256:def\",\"total\":{total},\"completed\":{half}}}"
        ),
        format!(
            "{{\"status\":\"pulling sha256:def\",\"digest\":\"sha256:def\",\"total\":{total},\"completed\":{total}}}"
        ),
        "{\"status\":\"verifying sha256 digest\"}".to_string(),
        "{\"status\":\"success\"}".to_string(),
    ]
}

fn tags_json(names: &[String]) -> String {
    let entries: Vec<String> = names
        .iter()
        .map(|name| {
            let family = if name.contains("embed") {
                "nomic".to_string()
            } else {
                name.split(':')
                    .next()
                    .unwrap_or("qwen2.5-coder")
                    .to_string()
            };
            let params: String = name
                .rsplit(':')
                .next()
                .unwrap_or("")
                .chars()
                .take_while(|c| c.is_ascii_digit() || *c == '.')
                .collect();
            let parameter_size = if params.is_empty() {
                String::new()
            } else {
                format!("{params}B")
            };
            format!(
                "{{\"name\":\"{name}\",\"model\":\"{name}\",\"size\":100000000,\
                 \"details\":{{\"family\":\"{family}\",\"parameter_size\":\"{parameter_size}\",\
                 \"quantization_level\":\"Q4_K_M\"}}}}"
            )
        })
        .collect();
    format!("{{\"models\":[{}]}}", entries.join(","))
}

fn find_bytes(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

impl PullMock {
    pub fn spawn() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let state = Arc::new(Mutex::new(MockState::default()));
        let shared = Arc::clone(&state);
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                match stream {
                    Ok(stream) => {
                        let shared = Arc::clone(&shared);
                        std::thread::spawn(move || handle_conn(stream, shared));
                    }
                    Err(_) => break,
                }
            }
        });
        Self {
            url: format!("http://{addr}"),
            state,
        }
    }

    pub fn set_tags(&self, names: Vec<String>) {
        self.state.lock().unwrap().tags = names;
    }

    pub fn queue_script(&self, lines: Vec<String>) {
        self.state.lock().unwrap().scripts.push_back(lines);
    }

    pub fn script_for_model(&self, model: &str, lines: Vec<String>) {
        self.state
            .lock()
            .unwrap()
            .scripts_by_model
            .insert(model.to_string(), lines);
    }

    pub fn set_delay_ms(&self, ms: u64) {
        self.state.lock().unwrap().delay_ms = ms;
    }

    pub fn pull_hits(&self) -> usize {
        self.state.lock().unwrap().pull_hits
    }
}

fn handle_conn(mut stream: std::net::TcpStream, state: Arc<Mutex<MockState>>) {
    let mut buf: Vec<u8> = Vec::new();
    let mut chunk = [0u8; 4096];
    let header_end = loop {
        match stream.read(&mut chunk) {
            Ok(0) => return,
            Ok(n) => {
                buf.extend_from_slice(&chunk[..n]);
                if let Some(pos) = find_bytes(&buf, b"\r\n\r\n") {
                    break pos + 4;
                }
            }
            Err(_) => return,
        }
    };
    let headers = String::from_utf8_lossy(&buf[..header_end]).to_string();
    let content_length: usize = headers
        .lines()
        .filter_map(|l| {
            let lower = l.to_lowercase();
            lower
                .starts_with("content-length:")
                .then(|| l.split(':').nth(1).unwrap().trim().parse().ok())
                .flatten()
        })
        .next()
        .unwrap_or(0);
    while buf.len() < header_end + content_length {
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => buf.extend_from_slice(&chunk[..n]),
            Err(_) => break,
        }
    }
    let path = headers
        .lines()
        .next()
        .unwrap_or("")
        .split_whitespace()
        .nth(1)
        .unwrap_or("")
        .to_string();
    let body = String::from_utf8_lossy(&buf[header_end..]).to_string();
    match path.as_str() {
        "/api/version" => {
            let _ = stream.write_all(
                b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nConnection: close\r\n\r\n{\"version\":\"0.17.3\"}",
            );
        }
        "/api/tags" => {
            let tags = state.lock().unwrap().tags.clone();
            let payload = tags_json(&tags);
            let _ = stream.write_all(
                format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nConnection: close\r\n\r\n{payload}").as_bytes(),
            );
        }
        "/api/pull" => {
            let model = serde_json::from_str::<serde_json::Value>(&body)
                .ok()
                .and_then(|v| v.get("model").and_then(|m| m.as_str()).map(str::to_string));
            let (script, delay) = {
                let mut st = state.lock().unwrap();
                st.pull_hits += 1;
                let script = match model.as_deref().and_then(|m| st.scripts_by_model.remove(m)) {
                    Some(s) => s,
                    None => st
                        .scripts
                        .pop_front()
                        .unwrap_or_else(default_success_script),
                };
                (script, st.delay_ms)
            };
            let _ = stream.write_all(
                b"HTTP/1.1 200 OK\r\nContent-Type: application/x-ndjson\r\nConnection: close\r\n\r\n",
            );
            for line in &script {
                if delay > 0 {
                    std::thread::sleep(Duration::from_millis(delay));
                }
                if stream.write_all(format!("{line}\n").as_bytes()).is_err() {
                    break;
                }
                let _ = stream.flush();
            }
            if script.iter().any(|l| l.contains("\"success\"")) {
                if let Some(model) = model {
                    let mut st = state.lock().unwrap();
                    if !st.tags.contains(&model) {
                        st.tags.push(model);
                    }
                }
            }
        }
        _ => {
            let _ = stream.write_all(b"HTTP/1.1 404 Not Found\r\nConnection: close\r\n\r\n{}");
        }
    }
}

pub fn profile(vram_mb: u64) -> HardwareProfile {
    HardwareProfile::synthetic(InferenceDevice::NvidiaGpu, vram_mb, 32_768)
}

/// Sink recording every status into a shared vec, in arrival order.
pub fn recording_sink() -> (
    Arc<dyn Fn(&PullStatus) + Send + Sync>,
    Arc<Mutex<Vec<PullStatus>>>,
) {
    let captured: Arc<Mutex<Vec<PullStatus>>> = Arc::new(Mutex::new(Vec::new()));
    let sink = {
        let captured = Arc::clone(&captured);
        Arc::new(move |status: &PullStatus| captured.lock().unwrap().push(status.clone()))
            as Arc<dyn Fn(&PullStatus) + Send + Sync>
    };
    (sink, captured)
}

/// Sleeper recording requested delays instead of sleeping.
pub fn recording_sleeper() -> (
    Arc<dyn Fn(Duration) + Send + Sync>,
    Arc<Mutex<Vec<Duration>>>,
) {
    let captured: Arc<Mutex<Vec<Duration>>> = Arc::new(Mutex::new(Vec::new()));
    let sleeper = {
        let captured = Arc::clone(&captured);
        Arc::new(move |d: Duration| captured.lock().unwrap().push(d))
            as Arc<dyn Fn(Duration) + Send + Sync>
    };
    (sleeper, captured)
}

/// Test config pointing at the mock with `pull_on_start = true`.
pub fn pull_config(mock: &PullMock) -> OllamaConfig {
    let mut config = crate::common::test_config().ollama;
    config.host = mock.url.clone();
    config.pull_on_start = true;
    config
}

/// Options for `mock` with a recording sink attached by the caller.
pub fn pull_options(mock: &PullMock) -> PullOptions {
    PullOptions::new(mock.url.clone())
}
