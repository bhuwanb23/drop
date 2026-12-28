//! `call_complete_structured` (sub-phase 2.5): non-streaming PLAN call
//! with Ollama `format` enforcement (schema mode on Ollama ≥ 0.5.0,
//! `"json"` fallback below), post-hoc validation, the correction loop,
//! and extraction-fallback escalation. Transport mirrors
//! `llm/embedding.rs` (direct POST + classified errors + retry loop),
//! not the streaming producer — a JSON document must arrive whole
//! before validation can run.

use std::sync::Arc;
use std::time::{Duration, Instant};

use agent_core::trace::TraceEvent;
use agent_core::types::ValidatedEditPlan;
use serde_json::{json, Value};
use uuid::Uuid;

use crate::ollama::llm::error::{classify_http_status, classify_reqwest_error};
use crate::ollama::llm::retry::{backoff_delay_ms, retry_decision, retry_seed, RetryDecision};
use crate::ollama::llm::types::{ChatMessage, DoneReason, Role};
use crate::ollama::llm::{LLMClient, LLMError, ModelRequest};

use super::correct::{build_correction_prompt, error_strings, is_regression};
use super::extract::extract_plan;
use super::prompt::{plan_system_prompt, FewShotPolicy};
use super::schema::{compressed_schema, schema_mode_supported};
use super::validate::{
    partial_recovery, validate_plan, PartialPlan, QualifiedNameChecker, ValidationReport,
};

/// Default PLAN context window when the request carries none (mirrors
/// `config.phases.plan_context_tokens`; the client stores only the
/// Ollama config section, so Phase 3 callers pass it explicitly).
const DEFAULT_PLAN_CONTEXT_TOKENS: u32 = 12_000;

/// Typed result of a structured call. `value` is `None` only when
/// validation failed, corrections were exhausted/regressed, and the
/// extraction fallback found nothing.
#[derive(Debug, Clone)]
pub struct StructuredResponse<T> {
    pub value: Option<T>,
    /// Raw model output text (last attempt), always present for debugging.
    pub raw_json: String,
    pub validation_report: ValidationReport,
    pub correction_attempts: u32,
    pub extraction_used: bool,
    pub model_name: String,
    pub prompt_tokens: u32,
    pub completion_tokens: u32,
}

/// Caller-supplied knobs for one structured call.
pub struct StructuredCallOptions<'a> {
    /// Max correction attempts after the initial call (from
    /// `config.phases.plan_max_correction_attempts`).
    pub max_corrections: u32,
    pub few_shot: &'a dyn FewShotPolicy,
    pub name_checker: &'a dyn QualifiedNameChecker,
}

struct AttemptOutcome {
    raw: String,
    prompt_tokens: u32,
    completion_tokens: u32,
    retry_count: u32,
    duration_ms: u64,
}

/// Strip leading `<think>…</think>` reasoning blocks (reasoning models
/// leak them ahead of the JSON; the two-step workaround is the Phase 3
/// caller's choice — stripping is the cheap insurance here).
fn strip_think(text: &str) -> &str {
    let mut rest = text.trim();
    while let Some(after_open) = rest.strip_prefix("<think>") {
        match after_open.find("</think>") {
            Some(end) => rest = after_open[end + "</think>".len()..].trim_start(),
            None => break,
        }
    }
    rest
}

fn synthetic_parse_report() -> ValidationReport {
    ValidationReport {
        passed: false,
        schema_errors: Vec::new(),
        referential_errors: Vec::new(),
        semantic_errors: vec!["response was not valid JSON".to_string()],
        semantic_warnings: Vec::new(),
        auto_corrections_applied: Vec::new(),
    }
}

/// Ensure the structured-output instructions ride on a system message.
fn inject_system_prompt(messages: &mut Vec<ChatMessage>, instructions: &str) {
    if let Some(system) = messages.iter_mut().find(|m| m.role == Role::System) {
        system.content = format!("{}\n\n{instructions}", system.content);
    } else {
        messages.insert(0, ChatMessage::system(instructions));
    }
}

fn add_budget(client: &LLMClient, tokens: u32) {
    match client.budget_tracker().lock() {
        Ok(mut budget) => budget.tokens_used = budget.tokens_used.saturating_add(tokens),
        Err(poisoned) => {
            let mut budget = poisoned.into_inner();
            budget.tokens_used = budget.tokens_used.saturating_add(tokens);
        }
    }
}

/// One non-streaming `/api/chat` attempt with the embedding-style
/// classified-error retry loop (pre-response failures only — a
/// received response is never retried).
async fn post_once(
    client: &LLMClient,
    model: &str,
    body: Value,
    timeout_secs: u64,
    request_id: Uuid,
) -> Result<AttemptOutcome, LLMError> {
    let config = client.ollama_config();
    let url = format!("{}/api/chat", client.host());
    let mut retry_count: u32 = 0;
    loop {
        let started = Instant::now();
        let send = async { client.http_client().post(&url).json(&body).send().await };
        let result = match tokio::time::timeout(Duration::from_secs(timeout_secs), send).await {
            Ok(Ok(response)) if response.status().is_success() => {
                let value: Value = response.json().await.map_err(|err| LLMError::Internal {
                    message: format!("failed to decode /api/chat response: {err}"),
                })?;
                let raw = value["message"]["content"]
                    .as_str()
                    .unwrap_or("")
                    .to_string();
                let to_u32 = |v: &Value| {
                    v.as_u64()
                        .map(|n| u32::try_from(n).unwrap_or(u32::MAX))
                        .unwrap_or(0)
                };
                Ok(AttemptOutcome {
                    raw,
                    prompt_tokens: to_u32(&value["prompt_eval_count"]),
                    completion_tokens: to_u32(&value["eval_count"]),
                    retry_count,
                    duration_ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
                })
            }
            Ok(Ok(response)) => {
                let status = response.status().as_u16();
                let err_body = response.text().await.ok();
                Err(classify_http_status(status, err_body, model))
            }
            Ok(Err(err)) => Err(classify_reqwest_error(&err, timeout_secs, retry_count)),
            Err(_elapsed) => Err(LLMError::Timeout {
                seconds: timeout_secs,
                retry_count,
            }),
        };
        match result {
            Ok(outcome) => return Ok(outcome),
            Err(err) => match retry_decision(&err, false, retry_count, config.max_retries) {
                RetryDecision::Retry => {
                    let delay = backoff_delay_ms(
                        retry_count + 1,
                        config.retry_base_delay_ms,
                        retry_seed(&request_id, retry_count + 1),
                    );
                    log::warn!(
                        "structured call retry {}/{} after {delay}ms: {err}",
                        retry_count + 1,
                        config.max_retries
                    );
                    tokio::time::sleep(Duration::from_millis(delay)).await;
                    retry_count += 1;
                }
                RetryDecision::Exhausted => {
                    return Err(LLMError::RetriesExhausted {
                        attempts: config.max_retries,
                        last_error: Box::new(err),
                    });
                }
                RetryDecision::Fatal => return Err(err),
            },
        }
    }
}

/// Generic structured call (sub-phase 3.5): initial constrained
/// generation under `schema`, then up to `opts.max_corrections`
/// targeted corrections (stopping early on error-count
/// regression), then the `extract` fallback. `validate` maps a
/// parsed JSON value to (report, corrected value); `partial`
/// recovers a partial view for correction prompts. The PLAN-C
/// entry point below is a thin wrapper preserving the pre-3.5
/// signature and trace behavior.
#[allow(clippy::too_many_arguments)]
pub async fn call_complete_structured_generic<T>(
    client: &Arc<LLMClient>,
    request: ModelRequest,
    opts: &StructuredCallOptions<'_>,
    schema: Value,
    instructions: String,
    validate: &(dyn Fn(&Value) -> (ValidationReport, Option<Value>) + Send + Sync),
    extract: &(dyn Fn(&str) -> Option<T> + Send + Sync),
    partial: &(dyn Fn(&Value) -> Option<PartialPlan> + Send + Sync),
) -> Result<StructuredResponse<T>, LLMError>
where
    T: serde::de::DeserializeOwned,
{
    let model = client.model_for(request.phase, request.prefer_reasoning);
    let temperature = request.temperature.unwrap_or(0.1);
    let timeout_secs = client.ollama_config().timeout_seconds.max(60);
    let format = if schema_mode_supported(client.version_tuple()) {
        schema
    } else {
        json!("json")
    };
    let num_ctx = client
        .resolve_context_window(&request)
        .unwrap_or(DEFAULT_PLAN_CONTEXT_TOKENS);

    let mut messages = request.messages.clone();
    inject_system_prompt(&mut messages, &instructions);

    let tracer = client.tracer();
    let mut total_prompt_tokens: u32 = 0;
    let mut total_completion_tokens: u32 = 0;
    let mut corrections: u32 = 0;
    let mut previous_errors: Option<u32> = None;
    // Assigned on every loop iteration before any break; the loop body
    // is entered unconditionally, so both are initialized post-loop.
    let mut last_report: ValidationReport;
    let mut last_raw: String;

    'outer: loop {
        let body = json!({
            "model": model,
            "messages": messages.iter().map(ChatMessage::to_json).collect::<Vec<_>>(),
            "stream": false,
            "format": format.clone(),
            "options": {"temperature": temperature, "num_ctx": num_ctx},
        });
        let _ = tracer.record(TraceEvent::ModelCallStarted {
            request_id: request.request_id,
            model_name: model.clone(),
            phase: request.phase,
            tool_count: 0,
            message_count: u32::try_from(messages.len()).unwrap_or(u32::MAX),
            temperature,
            max_tokens: request.max_tokens,
        });
        let outcome = match post_once(client, &model, body, timeout_secs, request.request_id).await
        {
            Ok(outcome) => outcome,
            Err(err) => {
                let _ = tracer.record(TraceEvent::ModelCallCompleted {
                    request_id: request.request_id,
                    done_reason: "error".to_string(),
                    prompt_tokens: 0,
                    completion_tokens: 0,
                    total_tokens: 0,
                    stream_duration_ms: 0,
                    first_token_latency_ms: 0,
                    retry_count: 0,
                    tool_calls_requested: 0,
                    text_content_length: 0,
                    estimated_prompt_tokens: 0,
                    token_count_estimated: false,
                });
                return Err(err);
            }
        };
        let _ = tracer.record(TraceEvent::ModelCallCompleted {
            request_id: request.request_id,
            done_reason: "stop".to_string(),
            prompt_tokens: outcome.prompt_tokens,
            completion_tokens: outcome.completion_tokens,
            total_tokens: outcome
                .prompt_tokens
                .saturating_add(outcome.completion_tokens),
            stream_duration_ms: outcome.duration_ms,
            first_token_latency_ms: 0,
            retry_count: outcome.retry_count,
            tool_calls_requested: 0,
            text_content_length: u32::try_from(outcome.raw.len()).unwrap_or(u32::MAX),
            estimated_prompt_tokens: 0,
            token_count_estimated: false,
        });
        if let Ok(mut metrics) = client.metrics_handle().lock() {
            metrics.record(
                outcome.prompt_tokens,
                outcome.completion_tokens,
                outcome.retry_count,
                0,
                DoneReason::Stop,
                0,
                outcome.duration_ms,
            );
        }
        add_budget(
            client,
            outcome
                .prompt_tokens
                .saturating_add(outcome.completion_tokens),
        );
        total_prompt_tokens = total_prompt_tokens.saturating_add(outcome.prompt_tokens);
        total_completion_tokens = total_completion_tokens.saturating_add(outcome.completion_tokens);
        last_raw = outcome.raw.clone();

        let candidate = strip_think(&outcome.raw);
        let (report, corrected): (ValidationReport, Option<Value>) =
            match serde_json::from_str::<Value>(candidate) {
                Ok(value) => validate(&value),
                Err(_) => (synthetic_parse_report(), None),
            };
        let current_errors = report.blocking_error_count();

        if corrections > 0 {
            if let Some(previous) = previous_errors {
                let _ = tracer.record(TraceEvent::PlanCorrectionAttempt {
                    attempt: corrections,
                    previous_error_count: previous,
                    new_error_count: current_errors,
                    errors: error_strings(&report),
                });
            }
        }

        if report.passed {
            let parsed: Option<T> = corrected
                .as_ref()
                .and_then(|value| serde_json::from_value(value.clone()).ok());
            if let Some(plan) = parsed {
                return Ok(StructuredResponse {
                    value: Some(plan),
                    raw_json: outcome.raw,
                    validation_report: report,
                    correction_attempts: corrections,
                    extraction_used: false,
                    model_name: model,
                    prompt_tokens: total_prompt_tokens,
                    completion_tokens: total_completion_tokens,
                });
            }
            // Passed validation but not deserializable into T: fall
            // through to the correction loop below.
        }

        let regressed =
            previous_errors.is_some_and(|previous| is_regression(previous, current_errors));
        previous_errors = Some(current_errors);
        last_report = report.clone();
        if regressed || corrections >= opts.max_corrections {
            break 'outer;
        }

        let partial_plan = corrected.as_ref().and_then(partial);
        let prompt = build_correction_prompt(&report, partial_plan.as_ref());
        messages.push(ChatMessage::assistant(outcome.raw.clone()));
        messages.push(ChatMessage::user(prompt));
        corrections += 1;
    }

    // Escalation: extraction fallback on the last raw output.
    let (value, extraction_used) = match extract(&last_raw) {
        Some(plan) => (Some(plan), true),
        None => (None, false),
    };
    if extraction_used {
        log::warn!("structured output recovered via extraction fallback");
    }
    Ok(StructuredResponse {
        value,
        raw_json: last_raw,
        validation_report: last_report,
        correction_attempts: corrections,
        extraction_used,
        model_name: model,
        prompt_tokens: total_prompt_tokens,
        completion_tokens: total_completion_tokens,
    })
}

/// PLAN-C entry point (pre-3.5 signature preserved): runs the
/// generic core with the ValidatedEditPlan schema, validating via
/// the 2.5 post-hoc checker, and emits the legacy
/// `PlanPhaseCompleted` trace for both outcomes.
pub async fn call_complete_structured(
    client: &Arc<LLMClient>,
    request: ModelRequest,
    opts: &StructuredCallOptions<'_>,
) -> Result<StructuredResponse<ValidatedEditPlan>, LLMError> {
    let tracer = client.tracer();
    let response = call_complete_structured_generic(
        client,
        request,
        opts,
        compressed_schema().clone(),
        plan_system_prompt(opts.few_shot.include_example()),
        &|value| {
            let (report, corrected) = validate_plan(value, opts.name_checker);
            (report, Some(corrected))
        },
        &extract_plan,
        &|value| Some(partial_recovery(value)),
    )
    .await?;
    let _ = tracer.record(TraceEvent::PlanPhaseCompleted {
        passed: response.value.is_some() && !response.extraction_used,
        correction_attempts: response.correction_attempts,
        extraction_used: response.extraction_used,
        node_count: response.value.as_ref().map_or(0, |plan| {
            u32::try_from(plan.nodes.len()).unwrap_or(u32::MAX)
        }),
        complexity: response.value.as_ref().map(|plan| plan.complexity),
        report_summary: response.validation_report.summary(),
    });
    Ok(response)
}
