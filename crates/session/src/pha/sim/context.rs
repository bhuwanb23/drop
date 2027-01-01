//! SIMContext input builder (Phase 4.1): derives the trace-derived
//! fields (recent actions, last tool calls) and the last model
//! response that the loop cannot supply from state alone. Phase 4.6
//! adds the Layer-4 loop-detection window and the loop-side query
//! embedding fill (`ensure_embeddings`).

use std::collections::HashMap;

use agent_core::trace::{canonical_json, sha256_hex};
use knowledge::embed::EmbeddingProvider;
use rusqlite::Connection;

use crate::ollama::llm::types::{ChatMessage, Role};

use super::super::state::PhaseStateMachine;
use super::types::{ToolCallRecord, TraceRecent};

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
    /// EXECUTE tool calls over the loop-detection window (4.6),
    /// chronological, with trace evidence hashes.
    pub loop_window: Vec<ToolCallRecord>,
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

/// Build the derived SIM inputs for this turn. `window_turns` is the
/// Layer-4 detection window in EXECUTE turns (4.6 config).
pub fn build_sim_inputs(
    state: &PhaseStateMachine,
    conn: &Connection,
    history: &[ChatMessage],
    window_turns: u8,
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

    let loop_window = build_loop_window(state, conn, window_turns);

    SimInputs {
        last_tool_calls,
        action_trace_recent,
        last_model_response,
        loop_window,
    }
}

/// Max entries in the loop embedding cache (4.6; clear-half
/// eviction when a batch would exceed it).
pub const LOOP_EMBED_CACHE_MAX: usize = 100;

/// Embed any window queries missing from `cache` with ONE batch
/// call (4.6 loop-side fill; fastembed sessions only — callers pass
/// `None` for Ollama-kind/absent providers, leaving the detector on
/// its lexical fallback). Failures degrade silently to no-cache.
pub fn ensure_embeddings(
    provider: Option<&(dyn EmbeddingProvider + 'static)>,
    cache: &mut HashMap<String, Vec<f32>>,
    queries: &[String],
) {
    let Some(provider) = provider else {
        return;
    };
    let mut missing: Vec<String> = Vec::new();
    for q in queries {
        if !cache.contains_key(q) && !missing.contains(q) {
            missing.push(q.clone());
        }
    }
    if missing.is_empty() {
        return;
    }
    if cache.len() + missing.len() > LOOP_EMBED_CACHE_MAX {
        let evict: Vec<String> = cache.keys().take(cache.len() / 2).cloned().collect();
        for key in evict {
            cache.remove(&key);
        }
    }
    if let Ok(vectors) = provider.embed_batch(&missing) {
        for (query, vector) in missing.into_iter().zip(vectors) {
            cache.insert(query, vector);
        }
    }
}

fn first_str(value: &serde_json::Value, keys: &[&str]) -> Option<String> {
    keys.iter()
        .find_map(|k| value.get(*k).and_then(|v| v.as_str()))
        .map(str::to_string)
}

/// Failed test names from a `run_tests` result envelope
/// (`result.results[]` with `status == "failed"`; bare `results[]`
/// tolerated). Truncated-output markers yield an empty set.
fn fail_set_from(output: &str) -> Vec<String> {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(output) else {
        return Vec::new();
    };
    let results = value
        .get("result")
        .and_then(|r| r.get("results"))
        .or_else(|| value.get("results"));
    let Some(results) = results.and_then(|r| r.as_array()) else {
        return Vec::new();
    };
    results
        .iter()
        .filter(|r| r.get("status").and_then(|s| s.as_str()) == Some("failed"))
        .filter_map(|r| r.get("name").and_then(|n| n.as_str()))
        .map(str::to_string)
        .collect()
}

/// Build the Layer-4 detection window (4.6): EXECUTE TOOL_CALL rows
/// from the last `window_turns` EXECUTE turns, paired to their
/// latest TOOL_RESULT by `tool_call_id` (fallback: unpaired rows
/// pair by tool_name order, mirroring the recent-trace logic).
fn build_loop_window(
    state: &PhaseStateMachine,
    conn: &Connection,
    window_turns: u8,
) -> Vec<ToolCallRecord> {
    let session_id = state.session_id.to_string();
    let min_turn_exclusive = i64::from(state.turn_counters.execute_turns) - i64::from(window_turns);
    let mut records: Vec<ToolCallRecord> = Vec::new();
    let mut call_ids: Vec<Option<String>> = Vec::new();
    let mut outputs: Vec<Option<String>> = Vec::new();
    if let Ok(mut stmt) = conn.prepare(
        "SELECT c.tool_name, c.turn_number, c.evidence_hash, c.tool_input, c.tool_call_id, \
         (SELECT r.evidence_hash FROM action_trace r \
          WHERE r.session_id = c.session_id AND r.tool_call_id = c.tool_call_id \
          AND r.action_type = 'TOOL_RESULT' \
          ORDER BY r.sequence_number DESC LIMIT 1), \
         (SELECT r.tool_output FROM action_trace r \
          WHERE r.session_id = c.session_id AND r.tool_call_id = c.tool_call_id \
          AND r.action_type = 'TOOL_RESULT' \
          ORDER BY r.sequence_number DESC LIMIT 1) \
         FROM action_trace c \
         WHERE c.session_id = ?1 AND c.action_type = 'TOOL_CALL' \
         AND c.phase = 'EXECUTE' AND c.turn_number > ?2 \
         ORDER BY c.sequence_number ASC",
    ) {
        let mapped = stmt.query_map(rusqlite::params![session_id, min_turn_exclusive], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, u32>(1)?,
                r.get::<_, Option<String>>(2)?,
                r.get::<_, Option<String>>(3)?,
                r.get::<_, Option<String>>(4)?,
                r.get::<_, Option<String>>(5)?,
                r.get::<_, Option<String>>(6)?,
            ))
        });
        if let Ok(iter) = mapped {
            for row in iter.flatten() {
                let (name, turn, hash, input, call_id, result_hash, output) = row;
                let input_text = input.unwrap_or_default();
                let parsed: serde_json::Value =
                    serde_json::from_str(&input_text).unwrap_or(serde_json::Value::Null);
                let arguments_hash =
                    hash.unwrap_or_else(|| sha256_hex(canonical_json(&parsed).as_bytes()));
                let path = first_str(&parsed, &["path", "file_path"]).map(|p| p.replace('\\', "/"));
                let content_hash = first_str(&parsed, &["new_text", "new_content"])
                    .map(|t| sha256_hex(t.as_bytes()));
                let targets = parsed
                    .get("targets")
                    .and_then(|t| t.as_array())
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|v| v.as_str())
                            .map(str::to_string)
                            .collect()
                    })
                    .unwrap_or_default();
                records.push(ToolCallRecord {
                    tool_name: name,
                    turn_number: turn,
                    arguments_hash,
                    result_hash,
                    input_preview: input_text.chars().take(200).collect(),
                    path,
                    content_hash,
                    entity_name: first_str(&parsed, &["name", "entity", "qualified_name"]),
                    include_body: parsed
                        .get("include_body")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false),
                    query: first_str(&parsed, &["query"]),
                    targets,
                    fail_set: Vec::new(),
                });
                call_ids.push(call_id);
                outputs.push(output);
            }
        }
    }
    // Fallback pairing for rows without tool_call_id: assign orphan
    // results (also id-less) by tool_name order.
    let mut orphans: Vec<(String, Option<String>, String)> = Vec::new();
    if let Ok(mut stmt) = conn.prepare(
        "SELECT tool_name, evidence_hash, tool_output FROM action_trace \
         WHERE session_id = ?1 AND action_type = 'TOOL_RESULT' \
         AND phase = 'EXECUTE' AND tool_call_id IS NULL \
         AND turn_number > ?2 ORDER BY sequence_number ASC",
    ) {
        let mapped = stmt.query_map(rusqlite::params![session_id, min_turn_exclusive], |r| {
            Ok((
                r.get::<_, Option<String>>(0)?,
                r.get::<_, Option<String>>(1)?,
                r.get::<_, Option<String>>(2)?,
            ))
        });
        if let Ok(iter) = mapped {
            for row in iter.flatten() {
                if let (Some(name), output) = (row.0, row.2) {
                    orphans.push((name, row.1, output.unwrap_or_default()));
                }
            }
        }
    }
    let mut used = vec![false; orphans.len()];
    for (i, record) in records.iter_mut().enumerate() {
        if record.tool_name == "run_tests" {
            if let Some(output) = outputs[i].as_deref() {
                record.fail_set = fail_set_from(output);
            }
        }
        if record.result_hash.is_some() || call_ids[i].is_some() {
            continue;
        }
        if let Some(pos) = orphans
            .iter()
            .enumerate()
            .find(|(j, (name, _, _))| !used[*j] && *name == record.tool_name)
            .map(|(j, _)| j)
        {
            used[pos] = true;
            record.result_hash = orphans[pos].1.clone();
            if record.tool_name == "run_tests" && record.fail_set.is_empty() {
                record.fail_set = fail_set_from(&orphans[pos].2);
            }
        }
    }
    records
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
