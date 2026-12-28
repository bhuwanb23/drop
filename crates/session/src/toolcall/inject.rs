//! Conversation injection (sub-phase 2.4): serialize dispatch outcomes
//! into the JSON strings Ollama expects as `tool` role message content,
//! truncate oversized results, and guard history integrity before each
//! request.

use std::collections::HashSet;

use agent_core::types::{AgentError, EsceLayer, Phase};
use serde_json::{json, Value};
use tools::ToolErrorKind;

use super::dispatch::ToolCallOutcome;
use crate::ollama::llm::{ChatMessage, ParsedToolCall};
use crate::pha::transitions::phase_str;

fn edit_authorized_for(layer: EsceLayer) -> bool {
    matches!(layer, EsceLayer::Code | EsceLayer::Dependency)
}

/// The exact JSON value placed under `"result"` / error fields for an
/// outcome — also what the tracer records as the tool output.
pub fn serialize_outcome_value(
    call: &ParsedToolCall,
    outcome: &ToolCallOutcome,
    phase: Phase,
) -> Value {
    let tool = &call.tool_name;
    match outcome {
        ToolCallOutcome::Success(output) => json!({
            "status": "success",
            "tool": tool,
            "result": output.content.to_value(),
        }),
        ToolCallOutcome::CacheHit(output) => json!({
            "status": "success",
            "tool": tool,
            "cached": true,
            "result": output.content.to_value(),
        }),
        ToolCallOutcome::PhaseViolation {
            available,
            authorized_phases,
        } => {
            let suggestion = format!(
                "Available tools in {}: {}",
                phase_str(phase),
                available.join(", ")
            );
            json!({
                "status": "error",
                "error_type": "phase_violation",
                "tool": tool,
                "message": format!(
                    "Tool '{tool}' is not available in the {} phase.",
                    phase_str(phase)
                ),
                "authorized_phases": authorized_phases
                    .iter()
                    .map(|p| phase_str(*p))
                    .collect::<Vec<_>>(),
                "available_in_this_phase": available,
                "suggestion": suggestion,
            })
        }
        ToolCallOutcome::ToolNotFound {
            name,
            did_you_mean,
            available,
            current_phase,
        } => {
            let mut value = json!({
                "status": "error",
                "error_type": "tool_not_found",
                "tool": name,
                "message": format!("Tool '{name}' does not exist."),
                "suggestion": format!(
                    "Available tools in {}: {}",
                    phase_str(*current_phase),
                    available.join(", ")
                ),
            });
            if let Some(suggested) = did_you_mean {
                value["did_you_mean"] = json!(suggested);
            }
            value
        }
        ToolCallOutcome::ValidationError {
            failure,
            schema_reminder,
        } => json!({
            "status": "error",
            "error_type": "validation_error",
            "tool": tool,
            "message": failure.message,
            "suggestion": failure.suggestion,
            "schema_reminder": schema_reminder,
        }),
        ToolCallOutcome::Rejected { unmet } => json!({
            "status": "rejected",
            "tool": tool,
            "reason": "DDE criteria not met",
            "unmet_criteria": unmet
                .iter()
                .map(|criterion| json!({
                    "criterion": criterion.criterion,
                    "detail": criterion.detail,
                }))
                .collect::<Vec<Value>>(),
            "instruction": "Address the unmet criteria before calling task_complete again",
        }),
        ToolCallOutcome::Cancelled { reason } => json!({
            "status": "cancelled",
            "tool": tool,
            "message": reason,
        }),
        ToolCallOutcome::LoopDetected { message } => json!({
            "status": "loop_detected",
            "tool": tool,
            "message": message,
        }),
        ToolCallOutcome::ExecutionError { error } => {
            let error_type = match error.kind {
                ToolErrorKind::Execution => "execution_error",
                ToolErrorKind::NotFound => "not_found",
                ToolErrorKind::Semantic => "semantic_error",
                ToolErrorKind::Permission => "permission_error",
                ToolErrorKind::Internal => "internal_error",
            };
            let mut value = json!({
                "status": "error",
                "error_type": error_type,
                "tool": tool,
                "message": error.message,
            });
            if let Some(layer) = error.esce_layer {
                value["esce_layer"] = json!(layer.to_string());
                value["edit_authorized"] = json!(edit_authorized_for(layer));
            }
            value
        }
    }
}

/// Truncate to `max_chars` characters with the standard omission suffix.
pub fn truncate_chars(text: &str, max_chars: usize) -> String {
    let total = text.chars().count();
    if total <= max_chars {
        return text.to_string();
    }
    let kept: String = text.chars().take(max_chars).collect();
    format!(
        "{kept}...[truncated, {} characters omitted]",
        total - max_chars
    )
}

/// Build the `tool` role message for one dispatched call. The
/// `tool_call_id` is always the call's own id (by construction — never
/// generated independently).
pub fn outcome_to_message(
    call: &ParsedToolCall,
    outcome: &ToolCallOutcome,
    phase: Phase,
    max_content_chars: usize,
) -> ChatMessage {
    let serialized = serialize_outcome_value(call, outcome, phase).to_string();
    let content = truncate_chars(&serialized, max_content_chars);
    ChatMessage::tool(content, call.call_id.to_string())
}

/// Integrity guard: every `tool` message must reference a `tool_call_id`
/// minted by an earlier assistant message. A mismatch is an injector
/// bug, not a model error — surfaced as `AgentError::Internal`.
pub fn validate_history(history: &[ChatMessage]) -> Result<(), AgentError> {
    let mut known: HashSet<String> = HashSet::new();
    for message in history {
        if message.role == crate::ollama::llm::Role::Assistant {
            for call in &message.tool_calls {
                known.insert(call.call_id.to_string());
            }
        }
        if message.role == crate::ollama::llm::Role::Tool {
            let referenced = message.tool_call_id.as_deref().unwrap_or_default();
            if !known.contains(referenced) {
                return Err(AgentError::Internal {
                    message: format!("tool result references unknown tool_call_id '{referenced}'"),
                    context: Some("validate_history".to_string()),
                });
            }
        }
    }
    Ok(())
}
