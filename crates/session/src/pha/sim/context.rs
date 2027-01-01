//! SIMContext input builder (Phase 4.1): derives the trace-derived
//! fields (recent actions, last tool calls) and the last model
//! response that the loop cannot supply from state alone.

use rusqlite::Connection;

use crate::ollama::llm::types::{ChatMessage, Role};

use super::super::state::PhaseStateMachine;
use super::types::TraceRecent;

/// Owned inputs for one SIMContext (borrowed by the context struct for
/// the duration of the runner call).
pub struct SimInputs {
    /// `(tool_name, input_json, success)` for the most recent tool
    /// calls (cap 10), paired TOOL_CALL → TOOL_RESULT.
    pub last_tool_calls: Vec<(String, serde_json::Value, bool)>,
    /// Last 20 trace rows, chronological.
    pub action_trace_recent: Vec<TraceRecent>,
    /// Content of the last plain-text assistant message, if any.
    pub last_model_response: Option<String>,
}

struct RawRow {
    action_type: String,
    phase: String,
    tool_name: Option<String>,
    tool_input: Option<String>,
    payload: String,
    turn: u32,
    output: Option<String>,
    sim_check: Option<String>,
    sim_verdict: Option<String>,
}

fn payload_success(payload: &str) -> Option<bool> {
    serde_json::from_str::<serde_json::Value>(payload)
        .ok()
        .and_then(|v| v.get("success").and_then(|s| s.as_bool()))
}

/// Build the derived SIM inputs for this turn.
pub fn build_sim_inputs(
    state: &PhaseStateMachine,
    conn: &Connection,
    history: &[ChatMessage],
) -> SimInputs {
    let mut rows: Vec<RawRow> = Vec::new();
    if let Ok(mut stmt) = conn.prepare(
        "SELECT action_type, phase, tool_name, tool_input, payload, turn_number, \
         tool_output, sim_check, sim_verdict \
         FROM action_trace WHERE session_id = ?1 \
         ORDER BY sequence_number DESC LIMIT 20",
    ) {
        let mapped = stmt.query_map(rusqlite::params![state.session_id.to_string()], |r| {
            Ok(RawRow {
                action_type: r.get(0)?,
                phase: r.get(1)?,
                tool_name: r.get(2)?,
                tool_input: r.get(3)?,
                payload: r.get(4)?,
                turn: r.get(5)?,
                output: r.get(6)?,
                sim_check: r.get(7)?,
                sim_verdict: r.get(8)?,
            })
        });
        if let Ok(rows_iter) = mapped {
            for row in rows_iter.flatten() {
                rows.push(row);
            }
        }
    }
    rows.reverse();

    let mut action_trace_recent = Vec::with_capacity(rows.len());
    let mut last_tool_calls: Vec<(String, serde_json::Value, bool)> = Vec::new();
    for row in &rows {
        let success = if row.action_type == "TOOL_RESULT" {
            payload_success(&row.payload)
        } else {
            None
        };
        action_trace_recent.push(TraceRecent {
            action_type: row.action_type.clone(),
            phase: row.phase.clone(),
            tool_name: row.tool_name.clone(),
            turn: row.turn,
            success,
            output: row.output.as_ref().map(|s| s.chars().take(500).collect()),
            tool_input: row.tool_input.clone(),
            sim_check: row.sim_check.clone(),
            sim_verdict: row.sim_verdict.clone(),
        });
        match row.action_type.as_str() {
            "TOOL_CALL" => {
                if let Some(name) = &row.tool_name {
                    let input = row
                        .tool_input
                        .as_deref()
                        .and_then(|s| serde_json::from_str(s).ok())
                        .unwrap_or(serde_json::Value::Null);
                    last_tool_calls.push((name.clone(), input, false));
                }
            }
            "TOOL_RESULT" => {
                if let (Some(name), Some(ok)) = (&row.tool_name, success) {
                    if let Some(entry) = last_tool_calls.iter_mut().rev().find(|e| &e.0 == name) {
                        entry.2 = ok;
                    }
                }
            }
            _ => {}
        }
    }
    if last_tool_calls.len() > 10 {
        let drop = last_tool_calls.len() - 10;
        last_tool_calls.drain(0..drop);
    }

    let last_model_response = history
        .iter()
        .rev()
        .find(|m| m.role == Role::Assistant && m.tool_calls.is_empty() && !m.content.is_empty())
        .map(|m| m.content.clone());

    SimInputs {
        last_tool_calls,
        action_trace_recent,
        last_model_response,
    }
}

/// Apply a `TrimHistory` modification (4.5): drop up to `n` oldest
/// messages after the first turn, cutting only at clean boundaries
/// (end of a tool round, or a turn start) and never touching the
/// first turn or the most recent complete turn. A turn starts at an
/// assistant message not preceded by a tool result (within-phase
/// history holds assistant/tool messages; the task context is
/// rebuilt per turn, so keeping the first turn wholly satisfies the
/// guide's first-message guard). Returns messages actually removed
/// (0 allowed).
pub fn apply_trim(history: &mut Vec<ChatMessage>, n: usize) -> usize {
    if n == 0 {
        return 0;
    }
    let starts: Vec<usize> = history
        .iter()
        .enumerate()
        .filter(|(i, m)| {
            m.role == Role::Assistant && (*i == 0 || history[i - 1].role != Role::Tool)
        })
        .map(|(i, _)| i)
        .collect();
    // Need at least first + one middle + last turn for a safe trim.
    if starts.len() < 3 {
        return 0;
    }
    let lo = starts[1];
    let hi = starts[starts.len() - 1]; // start of the final turn (kept)
    if hi <= lo {
        return 0;
    }
    let is_clean_cut =
        |i: usize| -> bool { i >= hi || history[i - 1].role == Role::Tool || starts.contains(&i) };
    // Largest clean cut within budget; failing that, the smallest
    // clean cut beyond budget (still before the final turn).
    let want = (lo + n).min(hi);
    let mut end = want;
    while end > lo && !is_clean_cut(end) {
        end -= 1;
    }
    if end == lo {
        let mut probe = want + 1;
        while probe < hi && !is_clean_cut(probe) {
            probe += 1;
        }
        if probe >= hi && !is_clean_cut(probe) {
            return 0;
        }
        end = probe;
    }
    let applied = end - lo;
    if applied == 0 {
        return 0;
    }
    history.drain(lo..end);
    applied
}
