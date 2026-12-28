//! Streaming pull executor (sub-phase 2.7): `POST /api/pull` over sync
//! ureq, NDJSON progress events folded into a per-model status
//! snapshot (phase machine, cross-layer aggregation, rolling speed +
//! ETA), retry with injected sleeper, cancellation flag, and the
//! embedding-in-parallel special case. Progress reaches the caller
//! through a sink callback; rendering is the caller's job.

use std::collections::{HashMap, VecDeque};
use std::io::{BufRead, BufReader};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::PullCandidate;

/// Pull lifecycle phases, mirroring Ollama's status strings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PullPhase {
    /// `"pulling manifest"` — layer list not known yet.
    Manifest,
    /// One or more layers downloading.
    Downloading,
    /// `"verifying sha256 digest"` — no download progress.
    Verifying,
    /// `"writing manifest"` / cleanup.
    Writing,
    /// Terminal `"success"`.
    Complete,
    /// Terminal failure (between retries or permanent).
    Failed,
}

/// Per-event progress snapshot handed to the sink and used by tests.
#[derive(Debug, Clone, PartialEq)]
pub struct PullStatus {
    pub model: String,
    pub phase: PullPhase,
    /// Overall percent across layers (0.0 until any layer is known).
    pub percent: f32,
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    /// Rolling 5 s average; `None` until ≥2 s of samples exist.
    pub speed_bps: Option<f64>,
    /// `(total - downloaded) / speed`; `None` without a speed.
    pub eta_secs: Option<f64>,
    pub layers_done: usize,
    pub layers_total: usize,
}

/// Terminal outcome of one model's pull.
#[derive(Debug, Clone, PartialEq)]
pub enum PullOutcome {
    Success {
        model: String,
        bytes: u64,
        duration: Duration,
    },
    FailedPermanently {
        model: String,
        attempts: u32,
        last_error: String,
    },
    Cancelled {
        model: String,
    },
}

impl PullOutcome {
    pub fn model(&self) -> &str {
        match self {
            Self::Success { model, .. }
            | Self::FailedPermanently { model, .. }
            | Self::Cancelled { model } => model,
        }
    }

    pub fn is_success(&self) -> bool {
        matches!(self, Self::Success { .. })
    }
}

/// Executor knobs. `Clone` shares the sleeper/sink/cancel through
/// `Arc`s so the embedding pull can run on its own thread.
#[derive(Clone)]
pub struct PullOptions {
    pub host: String,
    pub sleeper: Arc<dyn Fn(Duration) + Send + Sync>,
    pub cancel: Arc<AtomicBool>,
    pub sink: Arc<dyn Fn(&PullStatus) + Send + Sync>,
}

impl PullOptions {
    /// Production defaults: real sleeping, fresh cancel flag, no sink.
    pub fn new(host: impl Into<String>) -> Self {
        Self {
            host: host.into().trim_end_matches('/').to_string(),
            sleeper: Arc::new(std::thread::sleep),
            cancel: Arc::new(AtomicBool::new(false)),
            sink: Arc::new(|_| {}),
        }
    }

    pub fn with_sleeper(mut self, sleeper: Arc<dyn Fn(Duration) + Send + Sync>) -> Self {
        self.sleeper = sleeper;
        self
    }

    pub fn with_sink(mut self, sink: Arc<dyn Fn(&PullStatus) + Send + Sync>) -> Self {
        self.sink = sink;
        self
    }

    pub fn with_cancel(mut self, cancel: Arc<AtomicBool>) -> Self {
        self.cancel = cancel;
        self
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancel.load(Ordering::SeqCst)
    }
}

/// Retry delays between attempts 1→2 and 2→3 (guide policy).
const RETRY_DELAYS: [Duration; 2] = [Duration::from_secs(5), Duration::from_secs(30)];
const MAX_ATTEMPTS: u32 = 3;

/// Pull one model with retries. Emits a `PullStatus` per NDJSON event.
pub fn pull_one(opts: &PullOptions, model: &str) -> PullOutcome {
    let started = Instant::now();
    let mut last_error = String::new();
    for attempt in 1..=MAX_ATTEMPTS {
        if opts.is_cancelled() {
            return PullOutcome::Cancelled {
                model: model.to_string(),
            };
        }
        match attempt_pull(opts, model) {
            AttemptResult::Done(bytes) => {
                return PullOutcome::Success {
                    model: model.to_string(),
                    bytes,
                    duration: started.elapsed(),
                };
            }
            AttemptResult::Cancelled => {
                return PullOutcome::Cancelled {
                    model: model.to_string(),
                };
            }
            AttemptResult::Failed(error) => {
                last_error = error;
                if attempt < MAX_ATTEMPTS {
                    (opts.sink)(&status_only(model, PullPhase::Failed));
                    (opts.sleeper)(RETRY_DELAYS[(attempt - 1) as usize]);
                }
            }
        }
    }
    PullOutcome::FailedPermanently {
        model: model.to_string(),
        attempts: MAX_ATTEMPTS,
        last_error,
    }
}

enum AttemptResult {
    Done(u64),
    Failed(String),
    Cancelled,
}

fn status_only(model: &str, phase: PullPhase) -> PullStatus {
    PullStatus {
        model: model.to_string(),
        phase,
        percent: 0.0,
        downloaded_bytes: 0,
        total_bytes: 0,
        speed_bps: None,
        eta_secs: None,
        layers_done: 0,
        layers_total: 0,
    }
}

/// One streaming attempt: aggregate layer progress across interleaved
/// NDJSON events until `"success"`, an error event, EOF, or cancel.
fn attempt_pull(opts: &PullOptions, model: &str) -> AttemptResult {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(3600)))
        .build()
        .into();
    let url = format!("{}/api/pull", opts.host);
    let body = serde_json::json!({ "model": model, "stream": true });
    let mut response = match agent.post(&url).send_json(&body) {
        Ok(response) => response,
        Err(err) => return AttemptResult::Failed(err.to_string()),
    };
    let reader = response.body_mut().as_reader();
    let mut lines = BufReader::new(reader);
    let mut layers: HashMap<String, (u64, u64)> = HashMap::new();
    let mut phase = PullPhase::Manifest;
    let mut samples: VecDeque<(Instant, u64)> = VecDeque::new();

    let mut line = String::new();
    loop {
        if opts.is_cancelled() {
            return AttemptResult::Cancelled;
        }
        line.clear();
        match lines.read_line(&mut line) {
            Ok(0) => return AttemptResult::Failed("stream ended before success".to_string()),
            Ok(_) => {}
            Err(err) => return AttemptResult::Failed(format!("read error: {err}")),
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(value) = serde_json::from_str::<serde_json::Value>(trimmed) else {
            continue;
        };
        if let Some(error) = value.get("error").and_then(|v| v.as_str()) {
            return AttemptResult::Failed(error.to_string());
        }
        let Some(status) = value.get("status").and_then(|v| v.as_str()) else {
            continue;
        };
        if status == "success" {
            let snapshot = aggregate(model, phase, &layers, &mut samples);
            let mut done = snapshot;
            done.phase = PullPhase::Complete;
            let bytes = done.downloaded_bytes;
            (opts.sink)(&done);
            return AttemptResult::Done(bytes);
        }
        if let (Some(digest), Some(total), Some(completed)) = (
            value.get("digest").and_then(|v| v.as_str()),
            value.get("total").and_then(|v| v.as_u64()),
            value.get("completed").and_then(|v| v.as_u64()),
        ) {
            layers.insert(digest.to_string(), (total, completed));
            phase = PullPhase::Downloading;
        } else if status.starts_with("pulling sha256:") {
            phase = PullPhase::Downloading;
        } else if status == "verifying sha256 digest" {
            phase = PullPhase::Verifying;
        } else if status == "writing manifest" || status == "removing any unused layers" {
            phase = PullPhase::Writing;
        } else if status.starts_with("pulling manifest") {
            phase = PullPhase::Manifest;
        } else {
            continue;
        }
        let snapshot = aggregate(model, phase, &layers, &mut samples);
        (opts.sink)(&snapshot);
    }
}

fn aggregate(
    model: &str,
    phase: PullPhase,
    layers: &HashMap<String, (u64, u64)>,
    samples: &mut VecDeque<(Instant, u64)>,
) -> PullStatus {
    let mut total: u64 = 0;
    let mut downloaded: u64 = 0;
    let mut done: usize = 0;
    for (layer_total, completed) in layers.values() {
        total += layer_total;
        downloaded += completed;
        if *completed >= *layer_total && *layer_total > 0 {
            done += 1;
        }
    }
    samples.push_back((Instant::now(), downloaded));
    while let Some((at, _)) = samples.front() {
        if samples
            .back()
            .is_some_and(|last| last.0.duration_since(*at) > Duration::from_secs(5))
        {
            samples.pop_front();
        } else {
            break;
        }
    }
    let speed = speed_from(samples);
    let eta = match speed {
        Some(bps) if bps > 0.0 && total > downloaded => Some((total - downloaded) as f64 / bps),
        _ => None,
    };
    PullStatus {
        model: model.to_string(),
        phase,
        percent: if total > 0 {
            (downloaded as f32 / total as f32 * 100.0).min(100.0)
        } else {
            0.0
        },
        downloaded_bytes: downloaded,
        total_bytes: total,
        speed_bps: speed,
        eta_secs: eta,
        layers_done: done,
        layers_total: layers.len(),
    }
}

fn speed_from(samples: &VecDeque<(Instant, u64)>) -> Option<f64> {
    let (first_at, first_bytes) = samples.front()?;
    let (last_at, last_bytes) = samples.back()?;
    let span = last_at.duration_since(*first_at).as_secs_f64();
    if span < 2.0 || last_bytes <= first_bytes {
        return None;
    }
    Some((last_bytes - first_bytes) as f64 / span)
}

/// Pull every candidate in queue order; outcomes preserve order. An
/// embedding candidate (small) runs on its own thread in parallel with
/// the generative pulls (guide exception), joined at the end.
pub fn pull_all(opts: &PullOptions, candidates: &[PullCandidate]) -> Vec<PullOutcome> {
    let embedding_at = candidates.iter().position(|c| c.would_serve_tier.is_none());
    let parallel_at = match embedding_at {
        Some(at) if candidates.len() > 1 => Some(at),
        _ => None,
    };
    let thread = parallel_at.map(|at| {
        let emb_opts = opts.clone();
        let emb_model = candidates[at].model_name.clone();
        std::thread::spawn(move || pull_one(&emb_opts, &emb_model))
    });
    let mut outcomes: Vec<PullOutcome> = candidates
        .iter()
        .enumerate()
        .filter(|(i, _)| Some(*i) != parallel_at)
        .map(|(_, c)| pull_one(opts, &c.model_name))
        .collect();
    if let (Some(at), Some(handle)) = (parallel_at, thread) {
        let emb_model = candidates[at].model_name.clone();
        let emb_outcome = handle
            .join()
            .unwrap_or_else(|_| PullOutcome::FailedPermanently {
                model: emb_model,
                attempts: 0,
                last_error: "embedding pull thread panicked".to_string(),
            });
        outcomes.insert(at, emb_outcome);
    }
    outcomes
}

/// Human-readable download speed: KB/s under 1 MB/s, MB/s, then GB/s.
pub fn format_speed(bps: f64) -> String {
    if bps < 1_000_000.0 {
        format!("{} KB/s", (bps / 1_000.0).round() as u64)
    } else if bps < 1_000_000_000.0 {
        format!("{:.1} MB/s", bps / 1_000_000.0)
    } else {
        format!("{:.1} GB/s", bps / 1_000_000_000.0)
    }
}

/// `~1m 24s` / `~45s` / `~2h 5m` ETA rendering for progress lines.
pub fn format_eta(secs: f64) -> String {
    let total = secs.round() as u64;
    if total < 60 {
        format!("~{total}s")
    } else if total < 3600 {
        format!("~{}m {:02}s", total / 60, total % 60)
    } else {
        format!("~{}h {}m", total / 3600, (total % 3600) / 60)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speed_formatting_thresholds() {
        assert_eq!(format_speed(512.0), "1 KB/s");
        assert_eq!(format_speed(47_300_000.0), "47.3 MB/s");
        assert_eq!(format_speed(1_500_000_000.0), "1.5 GB/s");
    }

    #[test]
    fn eta_formatting() {
        assert_eq!(format_eta(45.0), "~45s");
        assert_eq!(format_eta(84.0), "~1m 24s");
        assert_eq!(format_eta(7500.0), "~2h 5m");
    }
}
