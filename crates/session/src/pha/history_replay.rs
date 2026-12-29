//! Conversation-history reconstruction for resume (sub-phase 3.8).
//!
//! The action trace is the ground truth: TOOL_CALL rows carry
//! tool name/args, TOOL_RESULT rows carry the exact content sent
//! to the model. (Assistant free-text is not traced —
//! `ModelResponseReceived` is never emitted since 2.3 — so
//! replay reconstructs the tool trajectory: one Assistant
//! tool-call message per round followed by its Tool results.
//! Pure-text turns carry no state and are omitted; the re-entry
//! message appended by the caller frames the resume.)

use agent_core::types::{Phase, SessionId};
use rusqlite::Connection;
use serde_json::Value;
use uuid::Uuid;

use crate::ollama::llm::{ChatMessage, ParsedToolCall};

use super::state::PhaseStateMachine;

fn estimate_chars(messages: &[ChatMessage]) -> usize {
    messages
        .iter()
        .map(|m| {
            m.content.len()
                + m.tool_calls
                    .iter()
                    .map(|c| c.raw_arguments_json.len() + c.tool_name.len())
                    .sum::<usize>()
        })
        .sum::<usize>()
        / 3
}

/// Rowid after which replay starts: the latest PHASE_TRANSITION
/// into `phase` (0 = whole session when the phase was entered
/// without a recorded transition, e.g. initial ORIENT).
fn replay_start_rowid(conn: &Connection, session_id: &SessionId, phase: Phase) -> i64 {
    let Ok(mut stmt) = conn.prepare(
        "SELECT rowid, coalesce(payload, '') FROM action_trace \
         WHERE session_id = ?1 AND action_type = 'PHASE_TRANSITION' ORDER BY rowid",
    ) else {
        return 0;
    };
    let Ok(rows) = stmt.query_map(rusqlite::params![session_id.to_string()], |row| {
        Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
    }) else {
        return 0;
    };
    let needle = format!("{:?}", phase);
    let mut start = 0;
    for row in rows.flatten() {
        if let Ok(value) = serde_json::from_str::<Value>(&row.1) {
            let to_phase = value
                .get("to_phase")
                .map_or_else(String::new, |v| v.to_string());
            if to_phase.contains(&needle) {
                start = row.0;
            }
        }
    }
    start
}

/// Rebuild the message history for `phase` from the trace,
/// trimmed (oldest tool rounds first) to `max_tokens` estimated
/// tokens. Returns empty when the trace has nothing usable —
/// callers fall back to a clean start.
pub fn replay_phase_messages(
    conn: &Connection,
    session_id: &SessionId,
    phase: Phase,
    max_tokens: usize,
) -> Vec<ChatMessage> {
    let start = replay_start_rowid(conn, session_id, phase);
    let phase_name = format!("{phase:?}").to_uppercase();
    let Ok(mut stmt) = conn.prepare(
        "SELECT action_type, coalesce(tool_name, ''), coalesce(tool_call_id, ''), \
         coalesce(tool_input, ''), coalesce(tool_output, '') \
         FROM action_trace \
         WHERE session_id = ?1 AND rowid > ?2 AND phase = ?3 \
         AND action_type IN ('TOOL_CALL', 'TOOL_RESULT') ORDER BY rowid",
    ) else {
        return Vec::new();
    };
    let Ok(rows) = stmt.query_map(
        rusqlite::params![session_id.to_string(), start, phase_name],
        |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
            ))
        },
    ) else {
        return Vec::new();
    };
    let mut messages: Vec<ChatMessage> = Vec::new();
    let mut pending: Vec<ParsedToolCall> = Vec::new();
    for row in rows.flatten() {
        let (action_type, tool_name, call_id, tool_input, tool_output) = row;
        if action_type == "TOOL_CALL" {
            let arguments: Value = serde_json::from_str(&tool_input).unwrap_or(Value::Null);
            pending.push(ParsedToolCall {
                call_id: Uuid::parse_str(&call_id).unwrap_or_else(|_| Uuid::new_v4()),
                tool_name,
                arguments,
                raw_arguments_json: tool_input,
            });
        } else if action_type == "TOOL_RESULT" {
            if !pending.is_empty() {
                messages.push(ChatMessage::assistant_tool_call(
                    String::new(),
                    std::mem::take(&mut pending),
                ));
            }
            messages.push(ChatMessage::tool(tool_output, call_id));
        }
    }
    if !pending.is_empty() {
        messages.push(ChatMessage::assistant_tool_call(String::new(), pending));
    }
    trim_oldest(&mut messages, max_tokens);
    messages
}

/// Drop oldest assistant/tool rounds until the estimate fits.
fn trim_oldest(messages: &mut Vec<ChatMessage>, max_tokens: usize) {
    while estimate_chars(messages) > max_tokens && messages.len() >= 2 {
        messages.drain(0..2);
    }
    while messages
        .first()
        .is_some_and(|m| m.role == crate::ollama::llm::types::Role::Tool)
    {
        messages.drain(0..1);
    }
}

/// The framing user message appended after reconstructed history
/// (guide re-entry wording per phase).
pub fn reentry_message(state: &PhaseStateMachine) -> ChatMessage {
    let text = match state.current_phase {
        Phase::Orient => {
            let found: Vec<&str> = state
                .orient_state
                .found_entities
                .iter()
                .map(|e| e.qualified_name.as_str())
                .collect();
            let mut out = format!(
                "Session resumed after interruption.\n\nPreviously found: {}\n\
                 Continue exploring the codebase, then produce the TaskPlan JSON.",
                if found.is_empty() {
                    "(none yet)".to_string()
                } else {
                    found.join(", ")
                }
            );
            if !found.is_empty() && state.orient_state.task_plan.is_none() {
                out.push_str(
                    "\nAnalysis appears nearly complete. \
                     Produce the TaskPlan JSON now if you have enough context.",
                );
            }
            out
        }
        Phase::Plan => format!(
            "Session resumed after interruption during PLAN (step {:?}).\n\
             Continue building the task plan from the saved progress.",
            state.plan_state.plan_step
        ),
        Phase::Execute => execute_reentry_text(state),
        Phase::Verify => "Session resumed after interruption during VERIFY.\n\
             Re-run the full test suite and lint, then call task_complete \
             if all checks pass."
            .to_string(),
    };
    ChatMessage::user(text)
}

fn execute_reentry_text(state: &PhaseStateMachine) -> String {
    let exec = &state.execute_state;
    let (completed_lines, current_desc, total) = match &state.plan_state.task_plan_full {
        Some(plan) => {
            let mut completed = Vec::new();
            let mut current = String::new();
            for (idx, id) in plan.topological_order.iter().enumerate() {
                let Some(node) = plan.nodes.iter().find(|n| n.node_id == *id) else {
                    continue;
                };
                if exec.completed_node_ids.contains(id) {
                    completed.push(format!(
                        "✓ {} ({:?}) — complete",
                        node.qualified_name, node.change_type
                    ));
                } else if current.is_empty() {
                    current = format!(
                        "{} ({:?}) — {}",
                        node.qualified_name, node.change_type, node.change_description
                    );
                    let _ = idx;
                }
            }
            (completed, current, plan.topological_order.len())
        }
        None => (Vec::new(), String::new(), 0),
    };
    let current_id = state
        .plan_state
        .task_plan_full
        .as_ref()
        .and_then(|p| p.topological_order.get(exec.current_node_index).copied());
    let mut out = format!(
        "Session resumed after interruption.\n\nResuming execution at node {} of {}.\n\n",
        exec.current_node_index + 1,
        total
    );
    if !completed_lines.is_empty() {
        out.push_str(&format!(
            "Previously completed:\n{}\n\n",
            completed_lines.join("\n")
        ));
    }
    if !current_desc.is_empty() {
        out.push_str(&format!(
            "Current node: {current_desc}\n\
             You were working on this node when the session was interrupted.\n"
        ));
    }
    if let Some(cid) = current_id {
        if let Some(result) = exec.last_test_results.get(&cid) {
            out.push_str(&format!(
                "Last test run before interruption: {} passing, {} failing.\n",
                result.pass_count, result.fail_count
            ));
        }
    }
    out.push_str("Continue editing and testing this node.");
    out
}
