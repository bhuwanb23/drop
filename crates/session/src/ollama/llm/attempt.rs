//! Attempt loop (sub-phase 2.3): sends one `/api/chat` request, pumps the
//! NDJSON body through the assembler, forwards/group text, and applies the
//! pre-first-token retry policy on failure.

use std::time::{Duration, Instant};

use serde_json::Value;
use tokio::sync::mpsc;
use tokio_stream::StreamExt as _;
use uuid::Uuid;

use super::assemble::Assembler;
use super::error::{classify_http_status, classify_reqwest_error, LLMError};
use super::request::{estimate_request_tokens, estimate_tokens};
use super::retry::{backoff_delay_ms, millis_u64, retry_decision, retry_seed, RetryDecision};
use super::types::{DoneReason, ModelChunk, ModelRequest, ModelResponse, ParsedToolCall};
use super::LLMClient;

/// Per-attempt forwarding state (grouping buffer + progress flags).
struct AttemptState {
    assembler: Assembler,
    group: String,
    group_pieces: u32,
    group_since: Instant,
    forwarded: bool,
    first_token_at: Option<Instant>,
}

impl Default for AttemptState {
    fn default() -> Self {
        Self {
            assembler: Assembler::default(),
            group: String::new(),
            group_pieces: 0,
            group_since: Instant::now(),
            forwarded: false,
            first_token_at: None,
        }
    }
}

pub(crate) struct InternalOk {
    pub(crate) response: ModelResponse,
    pub(crate) estimated_prompt_tokens: u32,
    pub(crate) token_count_estimated: bool,
}

pub(crate) struct InternalErr {
    pub(crate) error: LLMError,
    pub(crate) retry_count: u32,
}

type InternalResult = Result<InternalOk, InternalErr>;

impl LLMClient {
    pub(crate) async fn notify_retry(
        &self,
        err: &LLMError,
        attempt: u32,
        max_retries: u32,
        id: Uuid,
    ) {
        let delay = backoff_delay_ms(
            attempt,
            self.config.retry_base_delay_ms,
            retry_seed(&id, attempt),
        );
        let message =
            format!("Ollama: {err} — retrying in {delay}ms (attempt {attempt}/{max_retries})");
        log::warn!("{message}");
        self.send_log(&message);
        tokio::time::sleep(Duration::from_millis(delay)).await;
    }

    async fn flush_group(&self, attempt: &mut AttemptState) {
        if attempt.group.is_empty() {
            return;
        }
        if let Some(sink) = &self.sinks.tokens {
            let _ = sink.try_send(std::mem::take(&mut attempt.group));
        } else {
            attempt.group.clear();
        }
        attempt.forwarded = true;
        attempt.group_pieces = 0;
        attempt.group_since = Instant::now();
    }

    /// Apply one NDJSON line; returns Ok(true) when the done line was seen.
    async fn apply_line(
        &self,
        attempt: &mut AttemptState,
        tx: &mpsc::Sender<Result<ModelChunk, LLMError>>,
        raw_line: &[u8],
        line_start: u64,
    ) -> Result<bool, LLMError> {
        let text_line = String::from_utf8_lossy(raw_line);
        let trimmed = text_line.trim();
        if trimmed.is_empty() {
            return Ok(false);
        }
        let value: Value =
            serde_json::from_str(trimmed).map_err(|_| LLMError::MalformedStream {
                position: line_start,
                raw_bytes: trimmed.as_bytes().to_vec(),
            })?;
        let applied = attempt.assembler.apply(&value);
        if let Some(piece) = applied.text_piece {
            attempt.forwarded = true;
            let _ = tx.send(Ok(ModelChunk::Text(piece.clone()))).await;
            attempt.group.push_str(&piece);
            attempt.group_pieces += 1;
            if attempt.group_pieces >= 10
                || attempt.group_since.elapsed() >= Duration::from_millis(50)
            {
                self.flush_group(attempt).await;
            }
        }
        for call in applied.tool_calls {
            attempt.forwarded = true;
            let _ = tx.send(Ok(ModelChunk::ToolCall(call))).await;
        }
        Ok(attempt.assembler.saw_done)
    }

    /// Decide a failure's fate: `Ok(())` means "notify and retry" (caller
    /// increments its counter and continues); `Err` is the terminal outcome
    /// (fatal kind, already forwarded, or retries exhausted).
    async fn should_retry(
        &self,
        err: LLMError,
        forwarded: bool,
        retry_count: u32,
        request_id: Uuid,
    ) -> Result<(), InternalErr> {
        match retry_decision(&err, forwarded, retry_count, self.config.max_retries) {
            RetryDecision::Retry => {
                self.notify_retry(&err, retry_count + 1, self.config.max_retries, request_id)
                    .await;
                Ok(())
            }
            RetryDecision::Exhausted => Err(InternalErr {
                error: LLMError::RetriesExhausted {
                    attempts: self.config.max_retries,
                    last_error: Box::new(err),
                },
                retry_count,
            }),
            RetryDecision::Fatal => Err(InternalErr {
                error: err,
                retry_count,
            }),
        }
    }

    /// One send attempt: timeout-wrapped POST; non-success HTTP classified.
    async fn send_once(
        &self,
        url: &str,
        body: &Value,
        between_chunk: Duration,
        model_name: &str,
        retry_count: u32,
    ) -> Result<reqwest::Response, LLMError> {
        let outcome =
            tokio::time::timeout(between_chunk, self.client.post(url).json(body).send()).await;
        let response = match outcome {
            Ok(Ok(resp)) => resp,
            Ok(Err(err)) => {
                return Err(classify_reqwest_error(
                    &err,
                    self.config.timeout_seconds,
                    retry_count,
                ));
            }
            Err(_elapsed) => {
                return Err(LLMError::Timeout {
                    seconds: self.config.timeout_seconds,
                    retry_count,
                });
            }
        };
        if response.status().is_success() {
            return Ok(response);
        }
        let status = response.status().as_u16();
        let err_body = response.text().await.ok();
        Err(classify_http_status(status, err_body, model_name))
    }

    pub(crate) async fn run_attempts(
        &self,
        request: &ModelRequest,
        tx: &mpsc::Sender<Result<ModelChunk, LLMError>>,
        started_at: Instant,
    ) -> InternalResult {
        let model_name = self.model_for(request.phase, request.prefer_reasoning);
        let body = self.build_chat_request(request);
        let url = format!("{}/api/chat", self.host);
        let between_chunk = Duration::from_secs(self.config.timeout_seconds);
        let estimated_prompt = estimate_request_tokens(request);
        let mut retry_count: u32 = 0;
        let mut incomplete_retried = false;

        'attempts: loop {
            let mut attempt = AttemptState::default();
            let response = match self
                .send_once(&url, &body, between_chunk, &model_name, retry_count)
                .await
            {
                Ok(resp) => resp,
                Err(err) => {
                    match self
                        .should_retry(err, false, retry_count, request.request_id)
                        .await
                    {
                        Ok(()) => {
                            retry_count += 1;
                            continue 'attempts;
                        }
                        Err(internal) => return Err(internal),
                    }
                }
            };
            if retry_count > 0 {
                let message = format!("Ollama: reconnected after {retry_count} retries");
                log::info!("{message}");
                self.send_log(&message);
            }

            let mut stream = response.bytes_stream();
            let mut buffer: Vec<u8> = Vec::new();
            let mut line_start: u64 = 0;
            'chunks: loop {
                let chunk = tokio::time::timeout(between_chunk, stream.next()).await;
                let chunk_result = match chunk {
                    Err(_elapsed) => Err(LLMError::Timeout {
                        seconds: self.config.timeout_seconds,
                        retry_count,
                    }),
                    Ok(None) => break 'chunks,
                    Ok(Some(Ok(bytes))) => Ok(bytes),
                    Ok(Some(Err(err))) => Err(classify_reqwest_error(
                        &err,
                        self.config.timeout_seconds,
                        retry_count,
                    )),
                };
                let bytes = match chunk_result {
                    Ok(bytes) => bytes,
                    Err(err) => match self
                        .should_retry(err, attempt.forwarded, retry_count, request.request_id)
                        .await
                    {
                        Ok(()) => {
                            retry_count += 1;
                            continue 'attempts;
                        }
                        Err(internal) => return Err(internal),
                    },
                };
                if attempt.first_token_at.is_none() {
                    attempt.first_token_at = Some(Instant::now());
                }
                buffer.extend_from_slice(&bytes);
                while let Some(pos) = buffer.iter().position(|b| *b == b'\n') {
                    let line: Vec<u8> = buffer.drain(..=pos).collect();
                    let start = line_start;
                    line_start += line.len() as u64;
                    match self.apply_line(&mut attempt, tx, &line, start).await {
                        Ok(true) => break 'chunks,
                        Ok(false) => {}
                        Err(err) => {
                            return Err(InternalErr {
                                error: err,
                                retry_count,
                            });
                        }
                    }
                }
            }
            if !attempt.assembler.saw_done && !buffer.is_empty() {
                let line = std::mem::take(&mut buffer);
                if let Err(err) = self.apply_line(&mut attempt, tx, &line, line_start).await {
                    return Err(InternalErr {
                        error: err,
                        retry_count,
                    });
                }
            }
            self.flush_group(&mut attempt).await;

            // Resolve string-fragment tool arguments now the stream ended.
            let assembler = &mut attempt.assembler;
            let mut all_tool_calls = std::mem::take(&mut assembler.tool_calls);
            let pending = std::mem::take(&mut assembler.pending_args);
            let mut incomplete: Option<String> = None;
            for (name, raw) in pending {
                match serde_json::from_str::<Value>(&raw) {
                    Ok(arguments) => all_tool_calls.push(ParsedToolCall {
                        call_id: Uuid::new_v4(),
                        tool_name: name,
                        arguments: arguments.clone(),
                        raw_arguments_json: arguments.to_string(),
                    }),
                    Err(_) => {
                        if incomplete.is_none() {
                            incomplete = Some(raw);
                        }
                    }
                }
            }
            if let Some(accumulated) = incomplete {
                let err = LLMError::IncompleteToolCall {
                    accumulated_fragments: accumulated,
                };
                if !attempt.forwarded
                    && !incomplete_retried
                    && retry_count < self.config.max_retries
                {
                    incomplete_retried = true;
                    self.notify_retry(
                        &err,
                        retry_count + 1,
                        self.config.max_retries,
                        request.request_id,
                    )
                    .await;
                    retry_count += 1;
                    continue 'attempts;
                }
                return Err(InternalErr {
                    error: err,
                    retry_count,
                });
            }

            let assembler = &attempt.assembler;
            let token_count_estimated = !assembler.saw_counts;
            let prompt_tokens = if assembler.saw_counts {
                assembler.prompt_tokens
            } else {
                estimated_prompt
            };
            let completion_tokens = if assembler.saw_counts {
                assembler.completion_tokens
            } else {
                estimate_tokens(&assembler.text)
            };
            if assembler.saw_counts
                && estimated_prompt > 0
                && assembler.prompt_tokens.saturating_mul(2) <= estimated_prompt
            {
                let message = format!(
                    "Ollama token count anomaly: prompt_eval_count {} is far below estimate {estimated_prompt}",
                    assembler.prompt_tokens
                );
                log::info!("{message}");
                self.send_log(&message);
            }
            let mut done_reason = assembler.done_reason;
            if !all_tool_calls.is_empty() && done_reason == DoneReason::Stop {
                done_reason = DoneReason::ToolCall;
            }
            let final_model = if assembler.model_name.is_empty() {
                model_name.clone()
            } else {
                assembler.model_name.clone()
            };
            return Ok(InternalOk {
                response: ModelResponse {
                    request_id: request.request_id,
                    text_content: assembler.text.clone(),
                    tool_calls: all_tool_calls,
                    done_reason,
                    prompt_tokens,
                    completion_tokens,
                    total_tokens: prompt_tokens.saturating_add(completion_tokens),
                    model_name: final_model,
                    stream_duration_ms: millis_u64(started_at.elapsed()),
                    first_token_latency_ms: attempt
                        .first_token_at
                        .map(|at| millis_u64(at.duration_since(started_at)))
                        .unwrap_or(0),
                    retry_count,
                },
                estimated_prompt_tokens: estimated_prompt,
                token_count_estimated,
            });
        }
    }
}
