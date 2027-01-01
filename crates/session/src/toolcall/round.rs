//! Multi-tool round manager (sub-phase 2.4): one agent turn spans
//! multiple model round-trips. Each round either completes the turn
//! (text response) or dispatches the model's tool calls and loops with
//! the extended history. Parallel calls within one response execute
//! sequentially, in order (Phase 3 may parallelize).

use std::collections::HashSet;
use std::sync::Arc;

use agent_core::types::{AgentError, Phase};
use sha2::{Digest, Sha256};
use tools::ToolContext;

use super::dispatch::{Dispatcher, ToolCallOutcome};
use super::inject::{outcome_to_message, validate_history};
use super::schemas::tool_definitions_for;
use crate::ollama::llm::{ChatMessage, LLMClient, ModelRequest};

/// Result of one `run_turn` execution.
#[derive(Debug, Clone, PartialEq)]
pub struct TurnOutcome {
    /// Final assistant text (empty when the turn ended via task_complete
    /// without accompanying text).
    pub text: String,
    /// Tool-call rounds executed in this turn.
    pub rounds: u32,
    /// Total tool calls dispatched (including repeats blocked by the
    /// loop detector).
    pub tool_call_count: u32,
    /// The `task_complete` gate passed and the turn ended through it.
    pub task_complete: bool,
    /// The final text response was forced by withholding tools.
    pub stopped_by_limit: bool,
}

/// Run one turn: alternate model calls and tool dispatch until the model
/// answers with text, `task_complete` passes its gate, or the round
/// limit forces a text-only final request. `history` is extended in
/// place (assistant tool-call and tool-result messages per round).
///
/// `max_content_chars` bounds injected tool-result content
/// (`config.knowledge.tool_results_slot_tokens * 3` at the call site).
#[allow(clippy::too_many_arguments)]
pub async fn run_turn(
    client: &Arc<LLMClient>,
    dispatcher: &Dispatcher,
    ctx: &ToolContext,
    history: &mut Vec<ChatMessage>,
    phase: Phase,
    turn_number: u32,
    max_rounds: u32,
    max_content_chars: usize,
    model_override: Option<String>,
) -> Result<TurnOutcome, AgentError> {
    let mut seen: HashSet<(String, String)> = HashSet::new();
    let mut rounds: u32 = 0;
    let mut tool_call_count: u32 = 0;
    let mut nudged = false;
    loop {
        validate_history(history)?;
        let forced = rounds >= max_rounds;
        if forced && !nudged {
            nudged = true;
            history.push(ChatMessage::user(
                "Tool-call budget for this turn is exhausted. Respond with text only — no tool \
                 calls. If you were gathering information for a structured answer (such as a \
                 TaskPlan), produce that answer now from what you have already collected.",
            ));
        }
        let mut request = ModelRequest::new(phase, history.clone());
        request.model_override = model_override.clone();
        if !forced {
            request.tools = tool_definitions_for(phase);
        }
        let response = client.call_complete(request).await?;
        if response.tool_calls.is_empty() {
            history.push(ChatMessage::assistant(response.text_content.clone()));
            return Ok(TurnOutcome {
                text: response.text_content.clone(),
                rounds,
                tool_call_count,
                task_complete: false,
                stopped_by_limit: forced,
            });
        }
        if forced {
            // The model emitted tool calls even with tools withheld
            // (common for smaller models that answer with call-shaped
            // output). Degrade gracefully — end the turn with whatever
            // text arrived so the phase handler can extract/decide —
            // instead of failing the whole session (sub-phase 3.10
            // first-run fix).
            log::warn!(
                "model returned tool calls after tools were withheld; ending turn with text"
            );
            history.push(ChatMessage::assistant(response.text_content.clone()));
            return Ok(TurnOutcome {
                text: response.text_content.clone(),
                rounds,
                tool_call_count,
                task_complete: false,
                stopped_by_limit: true,
            });
        }
        history.push(ChatMessage::assistant_tool_call(
            response.text_content.clone(),
            response.tool_calls.clone(),
        ));
        let mut task_complete = false;
        for call in &response.tool_calls {
            tool_call_count += 1;
            let args_key = {
                let digest = Sha256::digest(call.arguments.to_string().as_bytes());
                format!("{digest:x}")
            };
            let outcome = if !seen.insert((call.tool_name.clone(), args_key)) {
                ToolCallOutcome::LoopDetected {
                    message: "Identical call already made this turn".to_string(),
                }
            } else {
                let outcome = dispatcher.dispatch(call, phase, turn_number, ctx);
                if call.tool_name == "task_complete" && outcome.is_success() {
                    task_complete = true;
                }
                outcome
            };
            history.push(outcome_to_message(call, &outcome, phase, max_content_chars));
            if task_complete {
                return Ok(TurnOutcome {
                    text: response.text_content.clone(),
                    rounds: rounds + 1,
                    tool_call_count,
                    task_complete: true,
                    stopped_by_limit: false,
                });
            }
        }
        rounds += 1;
        if rounds >= max_rounds {
            log::warn!(
                "Turn tool call limit reached ({rounds}/{max_rounds}) — forcing text response"
            );
        }
    }
}
