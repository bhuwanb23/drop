//! Streaming producer (sub-phase 2.3): one tokio task per call runs the
//! attempt/retry loop, assembles NDJSON chunks into a `ModelResponse`,
//! forwards grouped text to the token sink, emits per-piece chunks on the
//! call's channel, and closes out with trace + budget + metrics.
//!
//! Retries are **pre-first-token only**: once any text or tool chunk has
//! been forwarded, re-sending would duplicate consumer-visible output, so
//! mid-stream failures are terminal.

use std::sync::{Arc, Mutex};
use std::time::Instant;

use tokio::sync::mpsc;
use tokio_stream::wrappers::ReceiverStream;
use tokio_stream::StreamExt as _;

use agent_core::trace::TraceEvent;

use super::attempt::InternalErr;
use super::error::LLMError;
use super::request::estimate_request_tokens;
use super::retry::millis_u64;
use super::types::{ModelChunk, ModelRequest, ModelResponse};
use super::LLMClient;

/// Terminal outcome slot shared between producer task and `ModelStream`.
#[derive(Default)]
pub(crate) struct CallState {
    pub response: Option<ModelResponse>,
    pub error: Option<LLMError>,
}

/// Consumer handle for one streaming call: iterate chunks with
/// `next_chunk`, then call `finish` for the assembled response.
pub struct ModelStream {
    rx: ReceiverStream<Result<ModelChunk, LLMError>>,
    state: Arc<Mutex<CallState>>,
}

impl ModelStream {
    pub(crate) fn new(
        rx: ReceiverStream<Result<ModelChunk, LLMError>>,
        state: Arc<Mutex<CallState>>,
    ) -> Self {
        Self { rx, state }
    }

    pub async fn next_chunk(&mut self) -> Option<Result<ModelChunk, LLMError>> {
        self.rx.next().await
    }

    /// Drain any remaining chunks and return the assembled response (or
    /// the terminal error). Safe to call after fully consuming the stream.
    pub async fn finish(mut self) -> Result<ModelResponse, LLMError> {
        let mut stream_error: Option<LLMError> = None;
        while let Some(item) = self.rx.next().await {
            if let Err(err) = item {
                stream_error.get_or_insert(err);
            }
        }
        let mut state = match self.state.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        if let Some(response) = state.response.take() {
            return Ok(response);
        }
        match stream_error.or_else(|| state.error.take()) {
            Some(err) => Err(err),
            None => Err(LLMError::Internal {
                message: "stream ended without a response".to_string(),
            }),
        }
    }
}

impl LLMClient {
    pub(crate) fn send_log(&self, message: &str) {
        if let Some(sink) = &self.sinks.logs {
            let _ = sink.try_send(message.to_string());
        }
    }

    /// Producer task body: trace bracketing, attempt loop, accounting.
    pub(crate) async fn produce(
        self: Arc<Self>,
        request: ModelRequest,
        tx: mpsc::Sender<Result<ModelChunk, LLMError>>,
        state: Arc<Mutex<CallState>>,
    ) {
        let started_at = Instant::now();
        let model_name = self.model_for(request.phase, request.prefer_reasoning);
        let estimated_prompt = estimate_request_tokens(&request);
        let _ = self.tracer.record(TraceEvent::ModelCallStarted {
            request_id: request.request_id,
            model_name: model_name.clone(),
            phase: request.phase,
            tool_count: u32::try_from(request.tools.len()).unwrap_or(u32::MAX),
            message_count: u32::try_from(request.messages.len()).unwrap_or(u32::MAX),
            temperature: self.resolve_temperature(&request),
            max_tokens: request.max_tokens,
        });
        let outcome = match self.check_context_overflow(&request) {
            Ok(()) => self.run_attempts(&request, &tx, started_at).await,
            Err(err) => Err(InternalErr {
                error: err,
                retry_count: 0,
            }),
        };
        match outcome {
            Ok(ok) => {
                let response = ok.response;
                match self.budget.lock() {
                    Ok(mut budget) => {
                        budget.tokens_used =
                            budget.tokens_used.saturating_add(response.total_tokens);
                    }
                    Err(poisoned) => {
                        let mut budget = poisoned.into_inner();
                        budget.tokens_used =
                            budget.tokens_used.saturating_add(response.total_tokens);
                    }
                }
                let record = (
                    response.prompt_tokens,
                    response.completion_tokens,
                    response.retry_count,
                    response.tool_calls.len(),
                    response.done_reason,
                    response.first_token_latency_ms,
                    response.stream_duration_ms,
                );
                match self.metrics.lock() {
                    Ok(mut metrics) => metrics.record(
                        record.0, record.1, record.2, record.3, record.4, record.5, record.6,
                    ),
                    Err(poisoned) => poisoned.into_inner().record(
                        record.0, record.1, record.2, record.3, record.4, record.5, record.6,
                    ),
                }
                let _ = self.tracer.record(TraceEvent::ModelCallCompleted {
                    request_id: response.request_id,
                    done_reason: response.done_reason.label().to_string(),
                    prompt_tokens: response.prompt_tokens,
                    completion_tokens: response.completion_tokens,
                    total_tokens: response.total_tokens,
                    stream_duration_ms: response.stream_duration_ms,
                    first_token_latency_ms: response.first_token_latency_ms,
                    retry_count: response.retry_count,
                    tool_calls_requested: u32::try_from(response.tool_calls.len())
                        .unwrap_or(u32::MAX),
                    text_content_length: u32::try_from(response.text_content.len())
                        .unwrap_or(u32::MAX),
                    estimated_prompt_tokens: ok.estimated_prompt_tokens,
                    token_count_estimated: ok.token_count_estimated,
                });
                match state.lock() {
                    Ok(mut slot) => slot.response = Some(response),
                    Err(poisoned) => poisoned.into_inner().response = Some(response),
                }
                let _ = tx.send(Ok(ModelChunk::Done)).await;
            }
            Err(InternalErr { error, retry_count }) => {
                if matches!(error, LLMError::RetriesExhausted { .. }) {
                    let message =
                        format!("Ollama: giving up after {retry_count} retries — {error}");
                    log::warn!("{message}");
                    self.send_log(&message);
                }
                let _ = self.tracer.record(TraceEvent::ModelCallCompleted {
                    request_id: request.request_id,
                    done_reason: "error".to_string(),
                    prompt_tokens: 0,
                    completion_tokens: 0,
                    total_tokens: 0,
                    stream_duration_ms: millis_u64(started_at.elapsed()),
                    first_token_latency_ms: 0,
                    retry_count,
                    tool_calls_requested: 0,
                    text_content_length: 0,
                    estimated_prompt_tokens: estimated_prompt,
                    token_count_estimated: false,
                });
                match state.lock() {
                    Ok(mut slot) => slot.error = Some(error.clone()),
                    Err(poisoned) => poisoned.into_inner().error = Some(error.clone()),
                }
                let _ = tx.send(Err(error)).await;
            }
        }
    }
}
