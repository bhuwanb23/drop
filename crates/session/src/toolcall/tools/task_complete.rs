//! `task_complete` tool + the MVP DDE check (sub-phase 3.3):
//! ENTITY_EDITED (a traced edit_file/create_file call this
//! session) and TESTS_PASS (the latest traced run_tests result
//! reports passing tests). Shared with the dispatcher's DdeGate
//! so the gate and the tool verdict can never disagree. The full
//! DDE (caller-updated, lint, test quality) arrives Phases 5/10.

use serde_json::json;
use tools::{Tool, ToolContext, ToolOutput};

use crate::pha::dde::{criteria_label, evaluate_dde, failing_criteria};

use super::{arg_str, json_output, ToolServices};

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
        let dde = evaluate_dde(&conn, &ctx.session_id, &ctx.project_root);
        let failing = failing_criteria(&dde);
        let missing: Vec<String> = failing.iter().map(|(name, _)| name.clone()).collect();
        let summary_empty = summary.trim().is_empty();
        let accepted = failing.is_empty() && !summary_empty;
        let reason = if accepted {
            String::new()
        } else if summary_empty {
            "summary is empty. Provide a one-paragraph description of what was accomplished."
                .to_string()
        } else {
            "DDE criteria not met".to_string()
        };
        Ok(json_output(
            TASK_COMPLETE,
            json!({
                "accepted": accepted,
                "verdict": if accepted { "Complete" } else { "Blocked" },
                "missing_criteria": missing,
                "completion_summary": summary,
                "reason": reason,
                "dde": {
                    "entity_edited": criteria_label(&dde.entity_edited),
                    "caller_updated": criteria_label(&dde.caller_updated),
                    "tests_pass": criteria_label(&dde.tests_pass),
                    "lint_pass": criteria_label(&dde.lint_pass),
                    "all_nodes_complete": criteria_label(&dde.all_nodes_complete),
                },
            }),
        ))
    }
}
