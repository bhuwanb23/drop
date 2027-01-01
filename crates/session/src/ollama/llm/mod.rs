//! `LLMClient` wrapper (sub-phase 2.3): the single entry point between
//! every agent component and the Ollama HTTP API.
//!
//! The client is **async** (tokio) — the first async component in the
//! codebase, adopted per the 2.3 guide. Construction is synchronous and
//! needs no runtime; only the call methods are async. Everything that
//! needs a model response goes through here: phase routing, request
//! construction, streaming assembly, retries, token accounting, and
//! action-trace recording are implemented once.

pub mod assemble;
pub mod attempt;
mod embedding;
pub mod error;
pub mod metrics;
pub mod request;
pub mod retry;
pub mod stream;
pub mod types;

pub use error::LLMError;
pub use metrics::{CallMetrics, CallMetricsSnapshot};
pub use stream::ModelStream;
pub use types::{
    ChatMessage, DoneReason, ModelChunk, ModelRequest, ModelResponse, ParamType, ParsedToolCall,
    Role, ToolDefinition, ToolParam, ToolParameters,
};

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use agent_core::config::{Config, OllamaConfig};
use agent_core::trace::Tracer;
use agent_core::types::{BudgetTracker, Phase};
use serde_json::Value;
use tokio_stream::wrappers::ReceiverStream;

use super::tiers::{EmbeddingModelSelection, TierAssignment};
use super::{parse_version, OllamaState};

/// Optional tokio mpsc sinks for live display. Token sink receives grouped
/// text deltas as they stream; log sink receives retry/give-up notices.
/// `None` detaches that stream (Phase 3 wires the real TUI).
#[derive(Clone, Default)]
pub struct TokenSinks {
    pub tokens: Option<tokio::sync::mpsc::Sender<String>>,
    pub logs: Option<tokio::sync::mpsc::Sender<String>>,
}

/// The session-scoped model client. Immutable after construction; safe to
/// share across tasks via `Arc`. Per-call state lives in the producer task.
pub struct LLMClient {
    client: reqwest::Client,
    host: String,
    version: (u32, u32, u32),
    routing: HashMap<Phase, String>,
    reasoning_model: Option<String>,
    embedding_selection: EmbeddingModelSelection,
    context_windows: HashMap<Phase, u32>,
    config: OllamaConfig,
    tracer: Arc<Tracer>,
    budget: Arc<Mutex<BudgetTracker>>,
    metrics: Arc<Mutex<CallMetrics>>,
    sinks: TokenSinks,
    tool_cache: Arc<Mutex<HashMap<String, Vec<Value>>>>,
}

impl LLMClient {
    /// Build the client from completed health check + tier assignment.
    /// Sync: creates the reqwest client and routing table only.
    pub fn new(
        state: &OllamaState,
        assignment: &TierAssignment,
        config: &Config,
        budget: Arc<Mutex<BudgetTracker>>,
        tracer: Arc<Tracer>,
        sinks: TokenSinks,
    ) -> Self {
        let client = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(10))
            .user_agent(format!("agent/{}", env!("CARGO_PKG_VERSION")))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        let mut routing = HashMap::new();
        routing.insert(Phase::Orient, assignment.tier1_model.clone());
        routing.insert(Phase::Verify, assignment.tier1_model.clone());
        routing.insert(Phase::Plan, assignment.tier2_model.clone());
        // 4.4: EXECUTE normally runs Tier 2 (EGCE preview); the
        // retry rule escalates single turns to Tier 3 via
        // `ModelRequest.model_override`.
        routing.insert(Phase::Execute, assignment.tier2_model.clone());
        let mut context_windows = HashMap::new();
        context_windows.insert(Phase::Orient, assignment.context_window_tier1);
        context_windows.insert(Phase::Verify, assignment.context_window_tier1);
        // TierAssignment (2.2) records tier1/tier3 windows only; PLAN has
        // no stored window, so its overflow pre-check relies on an explicit
        // `ModelRequest.context_window` when the caller supplies one.
        context_windows.insert(Phase::Execute, assignment.context_window_tier3);
        Self {
            client,
            host: state.host.trim_end_matches('/').to_string(),
            version: parse_version(state.version.as_deref().unwrap_or("0.0.0")),
            routing,
            reasoning_model: assignment.reasoning_model.clone(),
            embedding_selection: assignment.embedding_model.clone(),
            context_windows,
            config: config.ollama.clone(),
            tracer,
            budget,
            metrics: Arc::new(Mutex::new(CallMetrics::default())),
            sinks,
            tool_cache: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    /// Resolve the model for a phase. `prefer_reasoning` (EXECUTE/PAMR,
    /// Phase 8) routes to the reasoning model when one was assigned.
    pub fn model_for(&self, phase: Phase, prefer_reasoning: bool) -> String {
        if prefer_reasoning {
            if let Some(reasoning) = &self.reasoning_model {
                return reasoning.clone();
            }
        }
        self.routing.get(&phase).cloned().unwrap_or_default()
    }

    /// Resolve the model for a whole request (4.4): an explicit
    /// `model_override` (retry-rule tier escalation) wins over
    /// reasoning preference and phase routing.
    pub fn model_for_request(&self, request: &ModelRequest) -> String {
        if let Some(model) = &request.model_override {
            return model.clone();
        }
        self.model_for(request.phase, request.prefer_reasoning)
    }

    // ── Crate-internal accessors for the structured-output transport
    // (sub-phase 2.5), which lives outside this module subtree. ──

    pub(crate) fn http_client(&self) -> &reqwest::Client {
        &self.client
    }

    pub(crate) fn host(&self) -> &str {
        &self.host
    }

    /// Parsed Ollama version `(major, minor, patch)`; `(0, 0, 0)` when unknown.
    pub fn version_tuple(&self) -> (u32, u32, u32) {
        self.version
    }

    pub(crate) fn budget_tracker(&self) -> &Arc<Mutex<BudgetTracker>> {
        &self.budget
    }

    pub(crate) fn tracer(&self) -> &Arc<Tracer> {
        &self.tracer
    }

    pub(crate) fn ollama_config(&self) -> &OllamaConfig {
        &self.config
    }

    pub(crate) fn metrics_handle(&self) -> &Arc<Mutex<CallMetrics>> {
        &self.metrics
    }

    /// Start a streaming call: spawns the producer task and returns the
    /// chunk handle immediately. Failures (including the context-overflow
    /// pre-check) surface as stream items / `finish()` errors so the
    /// Started/Completed trace pair always brackets the call — hence this
    /// constructor itself only fails if the runtime cannot spawn, which
    /// tokio surfaces as a panic, never an `Err` here.
    pub fn call_streaming(
        self: &Arc<Self>,
        request: ModelRequest,
    ) -> Result<ModelStream, LLMError> {
        let (tx, rx) = tokio::sync::mpsc::channel(64);
        let state = Arc::new(Mutex::new(stream::CallState::default()));
        let producer_state = state.clone();
        let client = self.clone();
        tokio::spawn(async move {
            client.produce(request, tx, producer_state).await;
        });
        Ok(ModelStream::new(ReceiverStream::new(rx), state))
    }

    /// Convenience wrapper: run a call to completion and return the
    /// assembled response (streamed chunks are drained internally).
    pub async fn call_complete(
        self: &Arc<Self>,
        request: ModelRequest,
    ) -> Result<ModelResponse, LLMError> {
        self.call_streaming(request)?.finish().await
    }

    /// Running call-performance summary (token totals, retry counts,
    /// latency averages) accumulated over this client's calls.
    pub fn metrics(&self) -> CallMetricsSnapshot {
        match self.metrics.lock() {
            Ok(metrics) => metrics.snapshot(),
            Err(poisoned) => poisoned.into_inner().snapshot(),
        }
    }
}
