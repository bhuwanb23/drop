//! VERIFY phase executor (sub-phase 3.7): one confirmation turn per
//! call — run the full suite/lint/diff, evaluate the DDE from the
//! trace, and either accept completion (evidence assembled + written
//! exactly once) or reject back toward EXECUTE with the failing
//! criteria named. Loop-driven like EXECUTE (3.6 precedent): turn
//! counters, budget handling, and Step-8 stay in `loop.rs`.

use std::path::Path;
use std::sync::{Arc, Mutex};

use agent_core::trace::TraceEvent;
use agent_core::types::{BudgetTracker, CompletionVerdict, DdeCriteria, Phase};
use rusqlite::Connection;
use tools::ToolContext;

use crate::ollama::llm::{ChatMessage, LLMClient};
use crate::toolcall::{run_turn, Dispatcher};

use super::context::BudgetPin;
use super::dde::{criteria_label, evaluate_dde, failing_criteria, latest_tests};
use super::evidence::{assemble_evidence, write_completion_evidence};
use super::runners::scan_verify_messages;
use super::state::PhaseStateMachine;
use super::transitions::tracker_tokens;
use super::LoopResult;
use super::SessionLoopParams;

const CRITERIA_TO_CHECK: [&str; 5] = [
    "ENTITY_EDITED",
    "CALLER_UPDATED",
    "TESTS_PASS",
    "LINT_PASS",
    "ALL_NODES_COMPLETE",
];

/// Outcome of one VERIFY turn, mapped by the loop arm.
#[derive(Debug)]
pub enum VerifyOutcome {
    /// task_complete accepted; evidence written.
    Accepted,
    /// task_complete rejected by the gate (or summary empty).
    Rejected {
        re_entry_planned: bool,
        failing: Vec<String>,
    },
    /// No completion attempt this turn; stay in VERIFY.
    Continue,
    /// The turn itself failed (model/tool infrastructure error).
    Failed,
}

fn emit_dde_check(state: &PhaseStateMachine, dde: &DdeCriteria) {
    let overall = if failing_criteria(dde).is_empty() {
        "Pass"
    } else {
        "Fail"
    };
    let _ = state.tracer.record(TraceEvent::DdeCheckCompleted {
        entity_edited: criteria_label(&dde.entity_edited).to_string(),
        caller_updated: criteria_label(&dde.caller_updated).to_string(),
        tests_pass: criteria_label(&dde.tests_pass).to_string(),
        lint_pass: criteria_label(&dde.lint_pass).to_string(),
        all_nodes_complete: criteria_label(&dde.all_nodes_complete).to_string(),
        overall_verdict: overall.to_string(),
    });
}

/// Run one VERIFY turn. Returns the outcome for the loop arm.
#[allow(clippy::too_many_arguments)]
pub async fn run_verify_turn(
    state: &mut PhaseStateMachine,
    conn: &Connection,
    client: &Arc<LLMClient>,
    dispatcher: &Dispatcher,
    tool_ctx: &ToolContext,
    assembled: &mut Vec<ChatMessage>,
    scan_start: usize,
    history: &mut Vec<ChatMessage>,
    turn_number: u32,
    _pin: &BudgetPin,
    budget: &Arc<Mutex<BudgetTracker>>,
    params: &SessionLoopParams,
) -> VerifyOutcome {
    let _ = state.tracer.record(TraceEvent::VerifyTurnStarted {
        turn_number: u8::try_from(turn_number).unwrap_or(u8::MAX),
        re_entry_number: state.verify_state.cycles,
        criteria_to_check: CRITERIA_TO_CHECK.iter().map(|c| c.to_string()).collect(),
    });
    let outcome = match run_turn(
        client,
        dispatcher,
        tool_ctx,
        assembled,
        Phase::Verify,
        turn_number,
        params.max_rounds,
        params.max_content_chars,
        None,
    )
    .await
    {
        Ok(outcome) => outcome,
        Err(_error) => return VerifyOutcome::Failed,
    };
    *history = assembled[2..].to_vec();
    let new_messages: Vec<ChatMessage> = history[scan_start..].to_vec();
    let scan = scan_verify_messages(&new_messages);
    if !scan.entities_modified.is_empty() {
        state.verify_state.entities_modified = scan.entities_modified.clone();
    }

    let dde = evaluate_dde(conn, &state.session_id, &tool_ctx.project_root);
    emit_dde_check(state, &dde);
    state.verify_state.dde_history.push(dde.clone());
    state.verify_state.last_dde = Some(dde.clone());
    let failing = failing_criteria(&dde);
    let failing_names: Vec<String> = failing.iter().map(|(name, _)| name.clone()).collect();

    if outcome.task_complete {
        // The dispatcher gate accepted mid-turn (same evaluation).
        let summary = if scan.summary.trim().is_empty() {
            outcome.text.clone()
        } else {
            scan.summary.clone()
        };
        let evidence = assemble_evidence(
            state,
            conn,
            budget,
            summary.clone(),
            state.verify_state.entities_modified.clone(),
            &dde,
            CompletionVerdict::Complete,
        );
        let written = write_completion_evidence(conn, state, &evidence);
        if written || state.verify_state.evidence_written {
            state.verify_state.evidence_written = true;
        }
        state.verify_state.completion_summary = Some(summary.clone());
        state.verify_state.last_rejection = None;
        let _ = state.tracer.record(TraceEvent::TaskCompleteAccepted {
            session_id: state.session_id,
            summary,
            entities_modified: state.verify_state.entities_modified.clone(),
            total_tokens: tracker_tokens(budget),
            total_turns: turn_number,
            dde_verdict: "Pass".to_string(),
        });
        return VerifyOutcome::Accepted;
    }

    if scan.task_complete_attempted {
        let names = if failing_names.is_empty() {
            vec!["SUMMARY_REQUIRED".to_string()]
        } else {
            failing_names.clone()
        };
        state.verify_state.last_rejection = Some(names.clone());
        let planned = state.verify_state.cycles < 2;
        let _ = state.tracer.record(TraceEvent::TaskCompleteRejected {
            failing_criteria: names.clone(),
            re_entry_planned: planned,
            re_entry_number: state.verify_state.cycles,
        });
        return VerifyOutcome::Rejected {
            re_entry_planned: planned,
            failing: names,
        };
    }

    state.verify_state.last_rejection = None;
    VerifyOutcome::Continue
}

fn nodes_total(state: &PhaseStateMachine) -> usize {
    if let Some(full) = &state.plan_state.task_plan_full {
        return full.nodes.len();
    }
    state
        .plan_state
        .validated_edit_plan
        .as_ref()
        .map_or(0, |plan| plan.topological_order.len())
}

/// Forced-completion assessment at the VERIFY turn limit (guide):
/// fraction ≥ 0.75 nodes complete AND latest tests failing < 3 ⇒
/// PartialComplete (evidence written, session COMPLETED);
/// otherwise Halted.
pub fn assess_forced_completion(
    state: &mut PhaseStateMachine,
    conn: &Connection,
    budget: &Arc<Mutex<BudgetTracker>>,
    project_root: &Path,
) -> LoopResult {
    let total = nodes_total(state);
    let completed = state.execute_state.completed_count();
    let fraction_ok = total > 0 && completed.saturating_mul(100) >= total.saturating_mul(75);
    let failures_ok = latest_tests(conn, &state.session_id).is_some_and(|r| r.fail < 3);
    if !(fraction_ok && failures_ok) {
        return LoopResult::Halted;
    }
    let dde = evaluate_dde(conn, &state.session_id, project_root);
    let summary = state
        .verify_state
        .completion_summary
        .clone()
        .unwrap_or_else(|| "Partial completion: VERIFY turn limit reached".to_string());
    let mut evidence = assemble_evidence(
        state,
        conn,
        budget,
        summary,
        state.verify_state.entities_modified.clone(),
        &dde,
        CompletionVerdict::PartialComplete,
    );
    if let Some(full) = &state.plan_state.task_plan_full {
        for node in &full.nodes {
            if !state
                .execute_state
                .completed_node_ids
                .contains(&node.node_id)
            {
                evidence
                    .blocking_reasons
                    .push(format!("Node not completed: {}", node.qualified_name));
            }
        }
    }
    let written = write_completion_evidence(conn, state, &evidence);
    if written || state.verify_state.evidence_written {
        state.verify_state.evidence_written = true;
    }
    state.verify_state.dde_history.push(dde.clone());
    state.verify_state.last_dde = Some(dde);
    LoopResult::PartialComplete
}

/// The lint command appropriate for a project shape, suggested in
/// the VERIFY task context. `None` when no known ecosystem marker
/// exists at the project root.
pub fn lint_command_for(project_root: &Path) -> Option<String> {
    if project_root.join("Cargo.toml").exists() {
        Some("cargo clippy".to_string())
    } else if project_root.join("pyproject.toml").exists()
        || project_root.join("ruff.toml").exists()
    {
        Some("ruff check .".to_string())
    } else if project_root.join("package.json").exists() {
        Some("eslint .".to_string())
    } else if project_root.join("go.mod").exists() {
        Some("go vet ./...".to_string())
    } else {
        None
    }
}
