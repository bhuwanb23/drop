//! `task_complete` tool + the MVP DDE check (sub-phase 3.3):
//! ENTITY_EDITED (a traced edit_file/create_file call this
//! session) and TESTS_PASS (the latest traced run_tests result
//! reports passing tests). Shared with the dispatcher's DdeGate
//! so the gate and the tool verdict can never disagree. The full
//! DDE (caller-updated, lint, test quality) arrives Phases 5/10.

use agent_core::types::SessionId;
use rusqlite::Connection;
use serde_json::json;
use tools::{Tool, ToolContext, ToolOutput};

use super::process::tests_passed_in;
use super::{arg_str, json_output, ToolServices};

/// Criterion names as reported to the model (guide T13).
pub(crate) fn missing_criteria(conn: &Connection, session_id: &SessionId) -> Vec<&'static str> {
    let mut missing = Vec::new();
    let edited: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM action_trace \
             WHERE session_id = ?1 AND tool_name IN ('edit_file', 'create_file') \
             AND action_type = 'TOOL_CALL'",
            rusqlite::params![session_id.to_string()],
            |row| row.get(0),
        )
        .unwrap_or(0);
    if edited == 0 {
        missing.push("ENTITY_EDITED");
    }
    let latest_tests: Option<String> = conn
        .query_row(
            "SELECT tool_output FROM action_trace \
             WHERE session_id = ?1 AND tool_name = 'run_tests' \
             AND action_type = 'TOOL_RESULT' ORDER BY rowid DESC LIMIT 1",
            rusqlite::params![session_id.to_string()],
            |row| row.get(0),
        )
        .ok()
        .flatten();
    let tests_pass = latest_tests.as_deref().is_some_and(tests_passed_in);
    if !tests_pass {
        missing.push("TESTS_PASS");
    }
    let completed_nodes: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM action_trace \
             WHERE session_id = ?1 AND action_type = 'NODE_COMPLETION_DETECTED'",
            rusqlite::params![session_id.to_string()],
            |row| row.get(0),
        )
        .unwrap_or(0);
    let nodes_json: Option<String> = conn
        .query_row(
            "SELECT nodes FROM task_plans WHERE session_id = ?1 ORDER BY rowid DESC LIMIT 1",
            rusqlite::params![session_id.to_string()],
            |row| row.get(0),
        )
        .unwrap_or(None);
    let total_nodes = nodes_json
        .as_deref()
        .and_then(|s| serde_json::from_str::<serde_json::Value>(s).ok())
        .and_then(|v| v.as_array().map(Vec::len))
        .unwrap_or(0);
    if total_nodes > 0 && completed_nodes < i64::try_from(total_nodes).unwrap_or(i64::MAX) {
        missing.push("ALL_NODES_COMPLETE");
    }
    missing
}

const TASK_COMPLETE: &str = "task_complete";

pub struct TaskCompleteTool {
    services: ToolServices,
}

impl TaskCompleteTool {
    pub fn new(services: ToolServices) -> Self {
        Self { services }
    }
}

impl Tool for TaskCompleteTool {
    fn name(&self) -> &str {
        TASK_COMPLETE
    }

    fn execute(
        &self,
        arguments: &serde_json::Value,
        ctx: &ToolContext,
    ) -> Result<ToolOutput, tools::ToolError> {
        let summary = arg_str(arguments, &["summary"]).unwrap_or_default();
        let conn = self.services.lock_conn();
        let missing = missing_criteria(&conn, &ctx.session_id);
        if missing.is_empty() {
            Ok(json_output(
                TASK_COMPLETE,
                json!({
                    "accepted": true,
                    "verdict": "Complete",
                    "missing_criteria": [],
                    "completion_summary": summary,
                }),
            ))
        } else {
            Ok(json_output(
                TASK_COMPLETE,
                json!({
                    "accepted": false,
                    "verdict": "Blocked",
                    "missing_criteria": missing,
                    "completion_summary": summary,
                }),
            ))
        }
    }
}
