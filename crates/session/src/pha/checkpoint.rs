//! Unified session checkpoint writer (sub-phase 3.8).
//!
//! One transaction persists everything the resume loader needs:
//! the `sessions` row (phase/turns/tokens + resume columns), the
//! `session_state` KV blobs (orient accumulation mirror, execute
//! progress, VERIFY DDE history, plan progress, budget tracker),
//! the extended `task_plans.checkpoint` payload, and a CHECKPOINT
//! trace event. Triggers: EXECUTE interval (execute.rs), phase
//! change / budget-Critical / cancellation (loop.rs).

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use agent_core::trace::TraceEvent;
use agent_core::types::{BudgetTracker, Phase};
use chrono::Utc;
use rusqlite::Connection;

use super::state::PhaseStateMachine;
use super::transitions::tracker_tokens;

/// Why a checkpoint was written (trace description only).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckpointReason {
    /// EXECUTE interval tick (3.6 behavior).
    Interval,
    /// Phase changed since the previous checkpoint.
    PhaseTransition,
    /// Budget entered CRITICAL.
    BudgetCritical,
    /// Interruption (Ctrl+C / cancel flag).
    Interruption,
    /// Budget exhausted final checkpoint.
    BudgetExhausted,
    /// SIM Layer-1 checkpoint verdict (4.1).
    Sim,
}

impl CheckpointReason {
    fn label(self) -> &'static str {
        match self {
            CheckpointReason::Interval => "interval",
            CheckpointReason::PhaseTransition => "phase-transition",
            CheckpointReason::BudgetCritical => "budget-critical",
            CheckpointReason::Interruption => "interruption",
            CheckpointReason::BudgetExhausted => "budget-exhausted",
            CheckpointReason::Sim => "sim",
        }
    }
}

fn orient_blob(state: &PhaseStateMachine) -> String {
    let orient = &state.orient_state;
    let value = serde_json::json!({
        "found_entities": orient.found_entities.iter().map(|e| serde_json::json!({
            "qualified_name": e.qualified_name,
            "file_path": e.file_path,
            "entity_type": e.entity_type,
            "signature": e.signature,
        })).collect::<Vec<_>>(),
        "explored_edges": orient.explored_edges,
        "file_signatures": orient.file_signatures.iter()
            .map(|(p, h)| (p.display().to_string(), h.clone()))
            .collect::<BTreeMap<_, _>>(),
        "schema_tables_seen": orient.schema_tables_seen,
        "search_queries_made": orient.search_queries_made,
        "total_tool_calls": orient.total_tool_calls,
        "violation_count": orient.violation_count,
    });
    value.to_string()
}

fn session_state_blobs(
    state: &PhaseStateMachine,
    budget: &Arc<Mutex<BudgetTracker>>,
) -> Vec<(String, String)> {
    let exec = &state.execute_state;
    let mut completed: Vec<u32> = exec.completed_node_ids.iter().map(|id| id.0).collect();
    completed.sort_unstable();
    let attempts: BTreeMap<String, u8> = exec
        .node_attempts
        .iter()
        .map(|(id, n)| (id.0.to_string(), *n))
        .collect();
    let test_results: BTreeMap<String, serde_json::Value> = exec
        .last_test_results
        .iter()
        .map(|(id, r)| {
            (
                id.0.to_string(),
                serde_json::json!({
                    "targets": r.targets,
                    "pass_count": r.pass_count,
                    "fail_count": r.fail_count,
                    "skip_count": r.skip_count,
                    "results": r.results,
                    "captured_turn": r.captured_turn,
                }),
            )
        })
        .collect();
    let budget_blob = match budget.lock() {
        Ok(tracker) => serde_json::to_string(&*tracker).unwrap_or_default(),
        Err(poisoned) => serde_json::to_string(&*poisoned.into_inner()).unwrap_or_default(),
    };
    let plan_progress = serde_json::json!({
        "plan_step": format!("{:?}", state.plan_state.plan_step),
        "has_constraint_document": state.plan_state.constraint_document.is_some(),
        "has_task_plan_full": state.plan_state.task_plan_full.is_some(),
        "has_validated_edit_plan": state.plan_state.validated_edit_plan.is_some(),
        "protocol_started": state.plan_state.protocol_started,
    })
    .to_string();
    vec![
        ("orient_accumulated_state".to_string(), orient_blob(state)),
        (
            "execute_completed_nodes".to_string(),
            serde_json::to_string(&completed).unwrap_or_default(),
        ),
        (
            "execute_node_attempts".to_string(),
            serde_json::to_string(&attempts).unwrap_or_default(),
        ),
        (
            "execute_last_test_results".to_string(),
            serde_json::to_string(&test_results).unwrap_or_default(),
        ),
        (
            "execute_session_commits".to_string(),
            serde_json::to_string(&exec.session_commits).unwrap_or_default(),
        ),
        (
            "execute_session_edited_files".to_string(),
            serde_json::to_string(&exec.session_edited_files).unwrap_or_default(),
        ),
        (
            "execute_consecutive_no_progress_turns".to_string(),
            exec.consecutive_no_progress_turns.to_string(),
        ),
        (
            "execute_last_pevg_score".to_string(),
            exec.last_pevg_score
                .map(|s| s.to_string())
                .unwrap_or_default(),
        ),
        (
            "execute_last_pevg_state".to_string(),
            exec.last_pevg_state
                .map(|s| s.as_str().to_string())
                .unwrap_or_default(),
        ),
        (
            "execute_last_attribution".to_string(),
            exec.last_attribution
                .map(|l| l.as_str().to_string())
                .unwrap_or_default(),
        ),
        (
            "execute_second_to_last_pevg_score".to_string(),
            exec.second_to_last_pevg_score
                .map(|s| s.to_string())
                .unwrap_or_default(),
        ),
        (
            "execute_node_ever_had_all_tests_pass".to_string(),
            serde_json::to_string(&exec.node_ever_had_all_tests_pass).unwrap_or_default(),
        ),
        (
            "execute_turns_on_node_with_tests_passing".to_string(),
            exec.turns_on_node_with_tests_passing.to_string(),
        ),
        (
            "execute_tests_passing_node".to_string(),
            exec.tests_passing_node
                .map(|id| id.0.to_string())
                .unwrap_or_default(),
        ),
        (
            "execute_checkpoint_commits".to_string(),
            serde_json::to_string(&exec.checkpoint_commits).unwrap_or_default(),
        ),
        (
            "execute_retry_count_this_session".to_string(),
            exec.retry_count_this_session.to_string(),
        ),
        (
            "execute_retry_count_per_node".to_string(),
            serde_json::to_string(
                &exec
                    .retry_count_per_node
                    .iter()
                    .map(|(k, v)| (k.0, *v))
                    .collect::<Vec<_>>(),
            )
            .unwrap_or_default(),
        ),
        (
            "execute_pending_model_escalation".to_string(),
            exec.pending_model_escalation
                .map(|t| t.to_string())
                .unwrap_or_default(),
        ),
        (
            "execute_escalation_cooldown_turns_remaining".to_string(),
            exec.escalation_cooldown_turns_remaining.to_string(),
        ),
        (
            "execute_drift_consecutive_turns".to_string(),
            exec.drift_consecutive_turns.to_string(),
        ),
        (
            "execute_consecutive_loop_turns".to_string(),
            exec.consecutive_loop_turns.to_string(),
        ),
        (
            "execute_teccs_trigger_requested".to_string(),
            exec.teccs_trigger_requested.to_string(),
        ),
        (
            "execute_preflight_failure_counts".to_string(),
            serde_json::to_string(
                &exec
                    .preflight_failure_counts
                    .iter()
                    .map(|(k, v)| (k.clone(), v.clone()))
                    .collect::<Vec<_>>(),
            )
            .unwrap_or_default(),
        ),
        (
            "verify_dde_check_history".to_string(),
            serde_json::to_string(&state.verify_state.dde_history).unwrap_or_default(),
        ),
        ("plan_progress".to_string(), plan_progress),
        ("budget_tracker_state".to_string(), budget_blob),
    ]
}

/// TECCS-specific detail recorded with a checkpoint (4.3).
#[derive(Debug, Clone)]
pub struct CheckpointDetail {
    /// TECCS description, recorded verbatim in the trace event.
    pub description: String,
    /// `CheckpointTrigger::as_str()` label.
    pub trigger_reason: String,
    /// Previous-turn PEVG score at checkpoint time.
    pub pevg_at_checkpoint: f32,
    /// Frozen-solution detector state.
    pub frozen_solution_detected: bool,
}

/// Write a full checkpoint for the session. Never panics; DB
/// failures are logged by the caller-visible trace omission only.
pub fn write_checkpoint(
    state: &mut PhaseStateMachine,
    conn: &Connection,
    budget: &Arc<Mutex<BudgetTracker>>,
    reason: CheckpointReason,
) {
    write_checkpoint_detailed(state, conn, budget, reason, None);
}

/// [`write_checkpoint`] with optional TECCS detail (4.3): when
/// present, the trace event carries the TECCS description,
/// trigger label, PEVG and frozen flag instead of the plain
/// reason-derived description.
pub fn write_checkpoint_detailed(
    state: &mut PhaseStateMachine,
    conn: &Connection,
    budget: &Arc<Mutex<BudgetTracker>>,
    reason: CheckpointReason,
    detail: Option<CheckpointDetail>,
) {
    // checkpoint_count keeps its 3.6 semantics (interval
    // checkpoints persisted); other reasons reuse the number.
    if reason == CheckpointReason::Interval {
        state.execute_state.checkpoint_count =
            state.execute_state.checkpoint_count.saturating_add(1);
    }
    let number = state.execute_state.checkpoint_count;
    let turn = state.turn_counters.total();
    let tokens = tracker_tokens(budget);
    let now = Utc::now().timestamp();
    let phase = state.current_phase;
    let session_id = state.session_id.to_string();

    let (completed_names, current_name, nodes_total) = checkpoint_names(state);
    let payload = serde_json::json!({
        "checkpoint_number": number,
        "turn_at_checkpoint": turn,
        "phase": format!("{phase:?}"),
        "current_node_index": state.execute_state.current_node_index,
        "completed_node_ids": state.execute_state.completed_node_ids
            .iter().map(|id| id.0).collect::<Vec<_>>(),
        "topological_order": state.plan_state.task_plan_full.as_ref()
            .map_or_else(Vec::new, |p| p.topological_order.iter().map(|id| id.0).collect::<Vec<_>>()),
        "cyclic_groups": state.plan_state.task_plan_full.as_ref()
            .map_or_else(Vec::new, |p| p.cyclic_groups.iter()
                .map(|g| g.iter().map(|id| id.0).collect::<Vec<_>>()).collect::<Vec<_>>()),
        "session_commits": state.execute_state.session_commits,
        "session_edited_files": state.execute_state.session_edited_files,
        "all_nodes_complete": state.execute_state.all_nodes_complete,
        "reason": reason.label(),
        "timestamp": Utc::now().to_rfc3339(),
    })
    .to_string();
    let blobs = session_state_blobs(state, budget);

    let written = (|| -> rusqlite::Result<()> {
        let tx = conn.unchecked_transaction()?;
        tx.execute(
            "UPDATE sessions SET phase = ?1, total_turns = ?2, tokens_used = ?3, \
             last_checkpoint_turn = ?4, resume_phase = ?5, resume_node_index = ?6, \
             updated_at = ?7 \
             WHERE session_id = ?8 AND status NOT IN ('COMPLETED', 'FAILED')",
            rusqlite::params![
                super::transitions::phase_str(phase),
                i64::from(turn),
                i64::from(tokens),
                i64::from(turn),
                super::transitions::phase_str(phase),
                i64::try_from(state.execute_state.current_node_index).unwrap_or(i64::MAX),
                now,
                session_id,
            ],
        )?;
        for (key, value) in &blobs {
            tx.execute(
                "INSERT OR REPLACE INTO session_state \
                 (state_id, session_id, state_key, state_value, written_at, checkpoint_turn) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                rusqlite::params![
                    uuid::Uuid::new_v4().to_string(),
                    session_id,
                    key,
                    value,
                    now,
                    i64::from(turn),
                ],
            )?;
        }
        tx.execute(
            "UPDATE task_plans SET checkpoint = ?1, checkpoint_count = ?2 \
             WHERE rowid = (SELECT MAX(rowid) FROM task_plans WHERE session_id = ?3)",
            rusqlite::params![payload, i64::from(number), session_id],
        )?;
        tx.commit()
    })();
    if written.is_err() {
        return;
    }
    let (description, trigger_reason, pevg_at_checkpoint, frozen) = match &detail {
        Some(d) => (
            d.description.clone(),
            d.trigger_reason.clone(),
            Some(d.pevg_at_checkpoint),
            d.frozen_solution_detected,
        ),
        None => (
            format!(
                "{}: nodes {} complete, current {current_name}",
                reason.label(),
                completed_names.len()
            ),
            reason.label().to_string(),
            None,
            false,
        ),
    };
    let _ = state.tracer.record(TraceEvent::Checkpoint {
        checkpoint_number: number,
        description,
        completed_nodes: completed_names,
        last_commit: state.execute_state.session_commits.last().cloned(),
        trigger_reason,
        pevg_at_checkpoint,
        frozen_solution_detected: frozen,
    });
    let _ = nodes_total;
}

fn checkpoint_names(state: &PhaseStateMachine) -> (Vec<String>, String, usize) {
    let Some(plan) = &state.plan_state.task_plan_full else {
        return (Vec::new(), "(none)".to_string(), 0);
    };
    let name_of = |id: agent_core::types::NodeId| {
        plan.nodes
            .iter()
            .find(|n| n.node_id == id)
            .map_or_else(|| "?".to_string(), |n| n.qualified_name.clone())
    };
    let completed: Vec<String> = state
        .execute_state
        .completed_node_ids
        .iter()
        .map(|id| name_of(*id))
        .collect();
    let current = plan
        .topological_order
        .get(state.execute_state.current_node_index)
        .map_or_else(|| "(none)".to_string(), |id| name_of(*id));
    (completed, current, plan.nodes.len())
}

/// Phase label used in `resume_phase` (matches sessions.phase CHECK).
pub fn phase_label(phase: Phase) -> &'static str {
    super::transitions::phase_str(phase)
}

/// Stamp the session HALTED with interruption metadata (3.8).
pub fn mark_interrupted(conn: &Connection, session_id: &str, reason: &str) {
    let now = Utc::now().timestamp();
    let _ = conn.execute(
        "UPDATE sessions SET status = 'HALTED', interrupted_at = ?1, \
         interruption_reason = ?2, updated_at = ?1 WHERE session_id = ?3",
        rusqlite::params![now, reason, session_id],
    );
}
