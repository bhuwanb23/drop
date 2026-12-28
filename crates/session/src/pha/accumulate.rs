//! ORIENT tool-output accumulation (sub-phase 3.4; split from
//! orient.rs for the ≤400-line file rule): folds one turn's new
//! messages into `OrientPhaseState` from tool call/result JSON.

use std::collections::HashMap;

use serde_json::Value;

use super::state::{EntitySummary, OrientPhaseState};
use crate::ollama::llm::{ChatMessage, Role};

// ─── Accumulation ─────────────────────────────────────────────────

fn upsert_entity(state: &mut OrientPhaseState, summary: EntitySummary) {
    if summary.qualified_name.is_empty() {
        return;
    }
    if let Some(existing) = state
        .found_entities
        .iter_mut()
        .find(|e| e.qualified_name == summary.qualified_name)
    {
        if !summary.signature.is_empty() {
            existing.signature = summary.signature;
        }
        if !summary.file_path.is_empty() {
            existing.file_path = summary.file_path;
        }
        if !summary.entity_type.is_empty() {
            existing.entity_type = summary.entity_type;
        }
    } else {
        state.found_entities.push(summary);
    }
}

fn push_edge(state: &mut OrientPhaseState, from: &str, edge_type: &str, to: &str) {
    if from.is_empty() || to.is_empty() {
        return;
    }
    let edge = (from.to_string(), edge_type.to_string(), to.to_string());
    if !state.explored_edges.contains(&edge) {
        state.explored_edges.push(edge);
    }
}

fn summary_from(value: &Value) -> EntitySummary {
    let text = |key: &str| value.get(key).and_then(Value::as_str).unwrap_or_default();
    EntitySummary {
        qualified_name: {
            let qualified = text("qualified_name");
            if qualified.is_empty() {
                text("name").to_string()
            } else {
                qualified.to_string()
            }
        },
        file_path: text("file_path").to_string(),
        entity_type: text("entity_type").to_string(),
        signature: text("signature").to_string(),
    }
}

/// Fold one turn's new messages into the accumulated ORIENT state.
/// Returns true when the batch contained a fresh out-of-scope
/// tool violation (edit_file/task_complete rejected in ORIENT).
pub fn accumulate_orient(state: &mut OrientPhaseState, messages: &[ChatMessage]) -> bool {
    let mut calls: HashMap<String, (String, Value)> = HashMap::new();
    for message in messages {
        for call in &message.tool_calls {
            state.total_tool_calls = state.total_tool_calls.saturating_add(1);
            calls.insert(
                call.call_id.to_string(),
                (call.tool_name.clone(), call.arguments.clone()),
            );
        }
    }
    let mut new_violation = false;
    for message in messages {
        if message.role != Role::Tool {
            continue;
        }
        let Ok(envelope) = serde_json::from_str::<Value>(&message.content) else {
            continue;
        };
        let tool_name = envelope
            .get("tool")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        if envelope.get("error_type").and_then(Value::as_str) == Some("phase_violation")
            && (tool_name == "edit_file" || tool_name == "task_complete")
        {
            state.violation_count = state.violation_count.saturating_add(1);
            new_violation = true;
            continue;
        }
        let Some(result) = envelope.get("result") else {
            continue;
        };
        let call_args = message
            .tool_call_id
            .as_ref()
            .and_then(|id| calls.get(&id.to_string()))
            .map(|(_, args)| args.clone());
        match tool_name.as_str() {
            "search_code" => {
                if let Some(query) = call_args
                    .as_ref()
                    .and_then(|args| args.get("query"))
                    .and_then(Value::as_str)
                {
                    let query = query.to_string();
                    if !state.search_queries_made.contains(&query) {
                        state.search_queries_made.push(query);
                    }
                }
                if let Some(results) = result.get("results").and_then(Value::as_array) {
                    for entry in results {
                        upsert_entity(state, summary_from(entry));
                    }
                }
            }
            "get_entity" => {
                if result.get("error_type").is_none() {
                    upsert_entity(state, summary_from(result));
                }
            }
            "get_callers" => {
                let target = result
                    .get("target")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                if let Some(callers) = result.get("callers").and_then(Value::as_array) {
                    for caller in callers {
                        let name = [
                            "qualified_name",
                            "caller_qualified_name",
                            "name",
                            "caller_name",
                        ]
                        .iter()
                        .find_map(|key| caller.get(*key).and_then(Value::as_str))
                        .unwrap_or_default();
                        push_edge(state, name, "calls", target);
                        if state
                            .found_entities
                            .iter()
                            .all(|e| e.qualified_name != name)
                        {
                            upsert_entity(
                                state,
                                EntitySummary {
                                    qualified_name: name.to_string(),
                                    file_path: caller
                                        .get("file_path")
                                        .and_then(Value::as_str)
                                        .unwrap_or_default()
                                        .to_string(),
                                    ..EntitySummary::default()
                                },
                            );
                        }
                    }
                }
            }
            "get_dependencies" => {
                let source = result
                    .get("entity")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                if let Some(deps) = result.get("direct_dependencies").and_then(Value::as_array) {
                    for dep in deps {
                        let edge_type = dep
                            .get("edge_type")
                            .and_then(Value::as_str)
                            .unwrap_or("references");
                        let to = dep
                            .get("qualified_name")
                            .and_then(Value::as_str)
                            .unwrap_or_default();
                        push_edge(state, source, edge_type, to);
                    }
                }
            }
            "get_file" => {
                let path = result
                    .get("path")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                let hash = result
                    .get("hash")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                if !path.is_empty() && !hash.is_empty() {
                    state
                        .file_signatures
                        .insert(std::path::PathBuf::from(path), hash.to_string());
                }
            }
            "get_schema" => {
                if let Some(table) = result.get("table").and_then(Value::as_str) {
                    if !state.schema_tables_seen.iter().any(|t| t == table) {
                        state.schema_tables_seen.push(table.to_string());
                    }
                }
                if let Some(tables) = result.get("tables").and_then(Value::as_array) {
                    for entry in tables {
                        if let Some(name) = entry.get("name").and_then(Value::as_str) {
                            if !state.schema_tables_seen.iter().any(|t| t == name) {
                                state.schema_tables_seen.push(name.to_string());
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }
    new_violation
}
