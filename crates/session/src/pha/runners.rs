//! Per-phase turn runners (sub-phase 3.1).
//!
//! PLAN runs the 2.5 structured-output machinery for real
//! (`call_complete_structured`). All other phases run one full
//! turn through the 2.4 `toolcall::run_turn` round manager
//! (streaming + dispatcher rounds until final text or an accepted
//! `task_complete`).

use std::sync::Arc;

use agent_core::types::{AgentError, TestOutcome, TestRunResult};
use knowledge::dfpep::{dfpep_walk, DFPEPConfig};
use rusqlite::Connection;

use crate::ollama::llm::{ChatMessage, LLMClient, ModelRequest, Role};
use crate::structured_output::call::{call_complete_structured, StructuredCallOptions};
use crate::structured_output::prompt::NoFewShotPolicy;
use crate::structured_output::validate::NoopQualifiedNameChecker;
use crate::toolcall::tools::process::tests_passed_in;

static FEW_SHOT: NoFewShotPolicy = NoFewShotPolicy;
static CHECKER: NoopQualifiedNameChecker = NoopQualifiedNameChecker;

/// Outcome of one PLAN structured turn.
pub struct PlanTurnOutcome {
    /// Validated plan when structured output (or its extraction
    /// fallback) produced one.
    pub plan: Option<agent_core::types::ValidatedEditPlan>,
    /// Prompt + completion tokens across all attempts of the call.
    pub tokens: u32,
    /// Correction attempts consumed.
    pub corrections: u32,
}

/// Run one PLAN turn: the structured-output call over the
/// assembler-built request. The loop owns request construction
/// and the plan-state attempt counters (sub-phase 3.2).
pub async fn run_plan_turn(
    client: &Arc<LLMClient>,
    request: ModelRequest,
    max_corrections: u32,
) -> Result<PlanTurnOutcome, AgentError> {
    let opts = StructuredCallOptions {
        max_corrections,
        few_shot: &FEW_SHOT,
        name_checker: &CHECKER,
    };
    let response = call_complete_structured(client, request, &opts).await?;
    Ok(PlanTurnOutcome {
        plan: response.value,
        tokens: response.prompt_tokens + response.completion_tokens,
        corrections: response.correction_attempts,
    })
}

/// DFPEP seeding between ORIENT and PLAN: walk the dependency
/// graph for `targets` and serialize the result as JSON for the
/// PLAN user message. Any failure (entities not in the graph,
/// traversal error) yields `None` — PLAN proceeds without it.
pub fn dfpep_seed_json(
    conn: &Connection,
    targets: &[String],
    config: &DFPEPConfig,
) -> Option<String> {
    if targets.is_empty() {
        return None;
    }
    let result = dfpep_walk(conn, targets, &[], "unknown", config).ok()?;
    serde_json::to_string(&result).ok()
}

/// What a scan of newly appended history messages observed.
#[derive(Debug, Default)]
pub struct HistoryScan {
    /// `file_path`/`path` arguments of edit_file/create_file calls.
    pub edited_files: Vec<String>,
    /// A `run_tests` tool call was seen.
    pub run_tests_seen: bool,
    /// A tool result in this scan reads as passing (real counts
    /// via `tests_passed_in`, after a run_tests call).
    pub tests_passed: bool,
    /// A `task_complete` tool call was seen (attempted).
    pub task_complete_attempted: bool,
}

/// Scan the messages appended during one turn for the loop's MVP
/// bookkeeping (edited files, test outcomes, completion attempts).
pub fn scan_new_messages(messages: &[ChatMessage]) -> HistoryScan {
    let mut scan = HistoryScan::default();
    for message in messages {
        for call in &message.tool_calls {
            match call.tool_name.as_str() {
                "edit_file" | "create_file" => {
                    let path = call
                        .arguments
                        .get("file_path")
                        .or_else(|| call.arguments.get("path"))
                        .and_then(serde_json::Value::as_str)
                        .map(ToString::to_string)
                        .unwrap_or_else(|| call.tool_name.clone());
                    if !scan.edited_files.contains(&path) {
                        scan.edited_files.push(path);
                    }
                }
                "run_tests" => scan.run_tests_seen = true,
                "task_complete" => scan.task_complete_attempted = true,
                _ => {}
            }
        }
    }
    if scan.run_tests_seen {
        for message in messages {
            if message.tool_call_id.is_some()
                && message.role == Role::Tool
                && tests_passed_in(&message.content)
            {
                scan.tests_passed = true;
            }
        }
    }
    scan
}

/// One `edit_file`/`create_file` call paired with its result.
#[derive(Debug, Clone, Default)]
pub struct EditCapture {
    pub path: String,
    pub success: bool,
    pub stage: Option<String>,
    pub message: String,
}

/// Tool-output accumulation for one EXECUTE turn (3.6): calls paired
/// with their results in appended order.
#[derive(Debug, Default)]
pub struct ExecuteScan {
    pub edits: Vec<EditCapture>,
    pub test_results: Vec<TestRunResult>,
    pub commits: Vec<String>,
    pub task_complete_attempted: bool,
    pub task_complete_rejection: Option<Vec<String>>,
}

fn find_key<'a>(value: &'a serde_json::Value, key: &str) -> Option<&'a serde_json::Value> {
    match value {
        serde_json::Value::Object(map) => {
            if let Some(found) = map.get(key) {
                return Some(found);
            }
            map.values().find_map(|v| find_key(v, key))
        }
        serde_json::Value::Array(items) => items.iter().find_map(|v| find_key(v, key)),
        _ => None,
    }
}

fn str_field<'a>(value: &'a serde_json::Value, keys: &[&str]) -> Option<&'a str> {
    keys.iter()
        .find_map(|k| find_key(value, k).and_then(serde_json::Value::as_str))
}

/// Scan one EXECUTE turn's new messages, pairing each tool result
/// with its originating call in order.
pub fn scan_execute_messages(messages: &[ChatMessage]) -> ExecuteScan {
    use serde_json::Value;
    let mut scan = ExecuteScan::default();
    let mut pending: std::collections::VecDeque<(String, Value)> =
        std::collections::VecDeque::new();
    for message in messages {
        for call in &message.tool_calls {
            pending.push_back((call.tool_name.clone(), call.arguments.clone()));
        }
        if message.role != Role::Tool {
            continue;
        }
        let Some((tool, args)) = pending.pop_front() else {
            continue;
        };
        let Ok(output) = serde_json::from_str::<Value>(&message.content) else {
            continue;
        };
        match tool.as_str() {
            "edit_file" | "create_file" => {
                let path = args
                    .get("file_path")
                    .or_else(|| args.get("path"))
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string();
                let success = matches!(find_key(&output, "success"), Some(Value::Bool(true)));
                scan.edits.push(EditCapture {
                    path,
                    success,
                    stage: str_field(&output, &["applied_stage"]).map(str::to_string),
                    message: str_field(&output, &["message", "error"])
                        .unwrap_or_default()
                        .to_string(),
                });
            }
            "run_tests" => {
                let mut targets = Vec::new();
                if let Some(arr) = args.get("targets").and_then(Value::as_array) {
                    targets = arr
                        .iter()
                        .filter_map(Value::as_str)
                        .map(ToString::to_string)
                        .collect();
                }
                let count_of = |k: &str| {
                    find_key(&output, k)
                        .and_then(Value::as_u64)
                        .map_or(0, |n| u32::try_from(n).unwrap_or(u32::MAX))
                };
                let mut results = Vec::new();
                if let Some(arr) = find_key(&output, "results").and_then(Value::as_array) {
                    for item in arr {
                        let name = str_field(item, &["name", "test", "test_name"])
                            .unwrap_or_default()
                            .to_string();
                        let passed =
                            if let Some(p) = find_key(item, "passed").and_then(Value::as_bool) {
                                p
                            } else {
                                matches!(
                                    str_field(item, &["status"])
                                        .map(str::to_ascii_lowercase)
                                        .as_deref(),
                                    Some("passed" | "pass" | "ok")
                                )
                            };
                        let detail = str_field(item, &["detail", "message", "output", "error"])
                            .unwrap_or_default()
                            .to_string();
                        results.push(TestOutcome {
                            name,
                            passed,
                            detail,
                        });
                    }
                }
                scan.test_results.push(TestRunResult {
                    targets,
                    pass_count: count_of("pass_count"),
                    fail_count: count_of("fail_count"),
                    skip_count: count_of("skip_count"),
                    results,
                    captured_turn: 0,
                });
            }
            "git_commit" => {
                if let Some(hash) = str_field(&output, &["commit_hash"]) {
                    scan.commits.push(hash.to_string());
                }
            }
            "task_complete" => {
                scan.task_complete_attempted = true;
                let accepted = matches!(find_key(&output, "accepted"), Some(Value::Bool(true)));
                if !accepted {
                    let mut criteria: Vec<String> = find_key(&output, "missing_criteria")
                        .and_then(Value::as_array)
                        .map_or_else(Vec::new, |a| {
                            a.iter()
                                .filter_map(Value::as_str)
                                .map(str::to_string)
                                .collect()
                        });
                    if criteria.is_empty() {
                        // Dispatcher gate rejection shape (inject.rs).
                        criteria = find_key(&output, "unmet_criteria")
                            .and_then(Value::as_array)
                            .map_or_else(Vec::new, |a| {
                                a.iter()
                                    .filter_map(|item| {
                                        find_key(item, "criterion")
                                            .and_then(Value::as_str)
                                            .map(str::to_string)
                                    })
                                    .collect()
                            });
                    }
                    scan.task_complete_rejection = Some(criteria);
                }
            }
            _ => {}
        }
    }
    scan
}

/// VERIFY-turn scan (3.7): the model's task_complete attempt details
/// (summary + entities_modified from the call arguments).
#[derive(Debug, Default)]
pub struct VerifyScan {
    pub task_complete_attempted: bool,
    pub summary: String,
    pub entities_modified: Vec<String>,
}

pub fn scan_verify_messages(messages: &[ChatMessage]) -> VerifyScan {
    let mut scan = VerifyScan::default();
    for message in messages {
        for call in &message.tool_calls {
            if call.tool_name != "task_complete" {
                continue;
            }
            scan.task_complete_attempted = true;
            if let Some(summary) = call.arguments.get("summary").and_then(|v| v.as_str()) {
                scan.summary = summary.to_string();
            }
            if let Some(list) = call
                .arguments
                .get("entities_modified")
                .and_then(|v| v.as_array())
            {
                scan.entities_modified = list
                    .iter()
                    .filter_map(|v| v.as_str().map(str::to_string))
                    .collect();
            }
        }
    }
    scan
}
