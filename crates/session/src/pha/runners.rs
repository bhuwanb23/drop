//! Per-phase turn runners (sub-phase 3.1).
//!
//! PLAN runs the 2.5 structured-output machinery for real
//! (`call_complete_structured`). All other phases run one full
//! turn through the 2.4 `toolcall::run_turn` round manager
//! (streaming + dispatcher rounds until final text or an accepted
//! `task_complete`).

use std::sync::Arc;

use agent_core::types::{AgentError, Phase};
use knowledge::dfpep::{dfpep_walk, DFPEPConfig};
use rusqlite::Connection;

use crate::ollama::llm::{ChatMessage, LLMClient, Role};
use crate::structured_output::call::{call_complete_structured, StructuredCallOptions};
use crate::structured_output::prompt::NoFewShotPolicy;
use crate::structured_output::validate::NoopQualifiedNameChecker;

use super::context::build_plan_request;
use super::state::PhaseStateMachine;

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

/// Run one PLAN turn: build the structured request and call
/// `call_complete_structured` with config-derived corrections.
pub async fn run_plan_turn(
    client: &Arc<LLMClient>,
    state: &mut PhaseStateMachine,
    dfpep_json: Option<&str>,
    max_corrections: u32,
) -> Result<PlanTurnOutcome, AgentError> {
    let messages = super::context::initial_messages(state, Phase::Plan, dfpep_json);
    let request = build_plan_request(state, messages);
    let opts = StructuredCallOptions {
        max_corrections,
        few_shot: &FEW_SHOT,
        name_checker: &CHECKER,
    };
    state.plan_state.structured_attempts += 1;
    let response = call_complete_structured(client, request, &opts).await?;
    state.plan_state.correction_attempts = response.correction_attempts;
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
    /// A tool result in this scan reads as passing (MVP heuristic:
    /// contains "pass" and not "fail", after a run_tests call).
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
            if message.tool_call_id.is_some() && message.role == Role::Tool {
                let lower = message.content.to_ascii_lowercase();
                if lower.contains("pass") && !lower.contains("fail") {
                    scan.tests_passed = true;
                }
            }
        }
    }
    scan
}
