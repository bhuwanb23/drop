//! Resume loader (sub-phase 3.8): reconstructs the in-memory
//! `PhaseStateMachine` + `BudgetTracker` for a HALTED session
//! from the sessions row, task_plans columns, session_state
//! blobs, and the action trace. Consistency verification lives
//! in `resume_check.rs`; history replay in `history_replay.rs`.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use agent_core::config::PhasesConfig;
use agent_core::trace::Tracer;
use agent_core::types::{
    AgentError, BudgetTracker, NodeId, Phase, SessionId, TaskComplexity, TestRunResult,
};
use rusqlite::Connection;
use serde_json::Value;

use crate::ollama::tiers::TierAssignment;

use super::resume_rebuild::{
    blob, find_key, load_task_plan_full, parse_plan_step, restore_orient, seed_turn_counters,
};
use super::state::{PhaseStateMachine, PlanStep};

/// Options controlling reconstruction.
#[derive(Debug, Clone, Default)]
pub struct ResumeOptions {
    /// Explicit budget override (`--budget-override`).
    pub budget_override: Option<u32>,
    /// Config budget for the session's complexity (adopted when
    /// larger than the interrupted tracker's budget).
    pub config_budget: u32,
    /// Force re-entry at this phase (`--restart-phase`).
    pub restart_phase: Option<Phase>,
}

/// A fully reconstructed session ready to verify + re-enter.
pub struct ResumedSession {
    pub state: PhaseStateMachine,
    pub budget: BudgetTracker,
    /// Effective budget exceeded the interrupted tracker's.
    pub budget_was_raised: bool,
    pub status_before: String,
    pub interruption_reason: Option<String>,
    pub interrupted_at: Option<i64>,
    pub resume_count_before: i64,
    pub git_branch: Option<String>,
    pub git_commit: Option<String>,
    pub last_checkpoint_turn: Option<i64>,
}

fn validation(message: String) -> AgentError {
    AgentError::Validation {
        message,
        findings: Vec::new(),
    }
}

pub(super) fn parse_phase(text: &str) -> Option<Phase> {
    match text.to_uppercase().as_str() {
        "ORIENT" => Some(Phase::Orient),
        "PLAN" => Some(Phase::Plan),
        "EXECUTE" => Some(Phase::Execute),
        "VERIFY" => Some(Phase::Verify),
        _ => None,
    }
}

/// Last successful edit turn per edited path (trace replay for
/// the detector's post-edit guard).
fn last_edit_turns(conn: &Connection, session_id: &SessionId) -> HashMap<String, u32> {
    let mut turns: HashMap<String, u32> = HashMap::new();
    let Ok(mut stmt) = conn.prepare(
        "SELECT turn_number, coalesce(tool_output, '') FROM action_trace \
         WHERE session_id = ?1 AND tool_name IN ('edit_file', 'create_file') \
         AND action_type = 'TOOL_RESULT' ORDER BY rowid",
    ) else {
        return turns;
    };
    let Ok(rows) = stmt.query_map(rusqlite::params![session_id.to_string()], |row| {
        Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
    }) else {
        return turns;
    };
    for row in rows.flatten() {
        let Ok(value) = serde_json::from_str::<Value>(&row.1) else {
            continue;
        };
        if !matches!(find_key(&value, "success"), Some(Value::Bool(true))) {
            continue;
        }
        if let Some(path) = find_key(&value, "path")
            .or_else(|| find_key(&value, "file_path"))
            .and_then(Value::as_str)
        {
            let turn = u32::try_from(row.0.max(0)).unwrap_or(u32::MAX);
            turns.insert(path.to_string(), turn);
        }
    }
    turns
}

#[allow(dead_code)]
pub(super) struct SessionRow {
    pub(super) status: String,
    pub(super) phase: String,
    pub(super) task_description: String,
    pub(super) complexity: Option<String>,
    pub(super) tokens_used: i64,
    pub(super) git_branch: Option<String>,
    pub(super) git_commit: Option<String>,
    pub(super) resume_count: i64,
    pub(super) resume_phase: Option<String>,
    pub(super) resume_node_index: Option<i64>,
    pub(super) last_checkpoint_turn: Option<i64>,
    pub(super) interrupted_at: Option<i64>,
    pub(super) interruption_reason: Option<String>,
    pub(super) updated_at: i64,
}

fn load_session_row(conn: &Connection, session_id: &SessionId) -> Result<SessionRow, AgentError> {
    conn.query_row(
        "SELECT status, phase, task_description, complexity, tokens_used, git_branch, \
         git_commit, resume_count, resume_phase, resume_node_index, last_checkpoint_turn, \
         interrupted_at, interruption_reason, updated_at \
         FROM sessions WHERE session_id = ?1",
        rusqlite::params![session_id.to_string()],
        |row| {
            Ok(SessionRow {
                status: row.get(0)?,
                phase: row.get(1)?,
                task_description: row.get(2)?,
                complexity: row.get(3)?,
                tokens_used: row.get(4)?,
                git_branch: row.get(5)?,
                git_commit: row.get(6)?,
                resume_count: row.get(7)?,
                resume_phase: row.get(8)?,
                resume_node_index: row.get(9)?,
                last_checkpoint_turn: row.get(10)?,
                interrupted_at: row.get(11)?,
                interruption_reason: row.get(12)?,
                updated_at: row.get(13)?,
            })
        },
    )
    .map_err(|_| {
        validation(format!(
            "no session matches '{session_id}'; see `agent session list`"
        ))
    })
}

fn check_eligible(row: &SessionRow, session_id: &SessionId) -> Result<(), AgentError> {
    match row.status.as_str() {
        "HALTED" | "RESUMED" => Ok(()),
        "RUNNING" => {
            let now = chrono::Utc::now().timestamp();
            if row.updated_at >= now - 60 {
                Err(validation(format!(
                    "session {session_id} appears to be running in another process; \
                     wait for it to finish or mark it halted first"
                )))
            } else {
                // Stale RUNNING = orphaned by a killed process;
                // treat as HALTED (orphan scan also stamps it).
                Ok(())
            }
        }
        "COMPLETED" => Err(validation(format!(
            "session {session_id} is COMPLETED and cannot be resumed; \
             see `agent session show {session_id}`"
        ))),
        "FAILED" => Err(validation(format!(
            "session {session_id} FAILED and cannot be resumed without addressing \
             the underlying issue; see `agent session show {session_id}`"
        ))),
        other => Err(validation(format!(
            "session {session_id} has status {other} and cannot be resumed"
        ))),
    }
}

pub(super) fn parse_complexity(text: &str) -> TaskComplexity {
    match text {
        "Moderate" => TaskComplexity::Moderate,
        "Complex" => TaskComplexity::Complex,
        _ => TaskComplexity::Simple,
    }
}

pub fn load_resume_state(
    conn: &Connection,
    session_id: &SessionId,
    config: &PhasesConfig,
    assignment: &TierAssignment,
    tracer: Arc<Tracer>,
    opts: &ResumeOptions,
) -> Result<ResumedSession, AgentError> {
    let row = load_session_row(conn, session_id)?;
    check_eligible(&row, session_id)?;
    let status_before = row.status.clone();

    let mut state = PhaseStateMachine::new(
        *session_id,
        row.task_description.clone(),
        config,
        assignment,
        tracer,
    );
    seed_turn_counters(conn, session_id, &mut state);

    // Plan (may be absent when interrupted pre-PLAN).
    let task_plan_full = load_task_plan_full(conn, session_id, &row);
    if let Some(full) = &task_plan_full {
        state.orient_state.task_plan = Some(full.task_plan.clone());
        state.plan_state.constraint_document = full.constraint_document.clone();
    }
    state.plan_state.task_plan_full = task_plan_full;

    // ORIENT blob.
    if let Some(text) = blob(conn, session_id, "orient_accumulated_state") {
        restore_orient(&mut state, &text);
    }

    // EXECUTE blobs.
    let exec = &mut state.execute_state;
    if let Some(text) = blob(conn, session_id, "execute_completed_nodes") {
        if let Ok(ids) = serde_json::from_str::<Vec<u32>>(&text) {
            exec.completed_node_ids = ids.into_iter().map(NodeId).collect();
        }
    }
    if let Some(text) = blob(conn, session_id, "execute_node_attempts") {
        if let Ok(map) = serde_json::from_str::<BTreeMap<String, u8>>(&text) {
            exec.node_attempts = map
                .into_iter()
                .filter_map(|(k, v)| k.parse::<u32>().ok().map(|n| (NodeId(n), v)))
                .collect();
        }
    }
    if let Some(text) = blob(conn, session_id, "execute_last_test_results") {
        if let Ok(map) = serde_json::from_str::<BTreeMap<String, TestRunResult>>(&text) {
            exec.last_test_results = map
                .into_iter()
                .filter_map(|(k, v)| k.parse::<u32>().ok().map(|n| (NodeId(n), v)))
                .collect();
        }
    }
    if let Some(text) = blob(conn, session_id, "execute_session_commits") {
        if let Ok(v) = serde_json::from_str::<Vec<String>>(&text) {
            exec.session_commits = v;
        }
    }
    if let Some(text) = blob(conn, session_id, "execute_session_edited_files") {
        if let Ok(v) = serde_json::from_str::<Vec<String>>(&text) {
            exec.session_edited_files = v;
        }
    }
    // 4.2: PEVG streak/score/state + last FLAE attribution.
    if let Some(text) = blob(conn, session_id, "execute_consecutive_no_progress_turns") {
        if let Ok(v) = text.parse::<u32>() {
            exec.consecutive_no_progress_turns = v;
        }
    }
    if let Some(text) = blob(conn, session_id, "execute_last_pevg_score") {
        if let Ok(v) = text.parse::<f32>() {
            exec.last_pevg_score = Some(v);
        }
    }
    if let Some(text) = blob(conn, session_id, "execute_last_pevg_state") {
        exec.last_pevg_state = crate::pha::sim::pevg::PevgState::from_label(&text);
    }
    if let Some(text) = blob(conn, session_id, "execute_last_attribution") {
        exec.last_attribution = crate::pha::sim::types::FailureLayer::from_label(&text);
    }
    // 4.3: TECCS pevg history, first-pass marks, frozen counter,
    // and git checkpoint commits.
    if let Some(text) = blob(conn, session_id, "execute_second_to_last_pevg_score") {
        if let Ok(v) = text.parse::<f32>() {
            exec.second_to_last_pevg_score = Some(v);
        }
    }
    if let Some(text) = blob(conn, session_id, "execute_node_ever_had_all_tests_pass") {
        if let Ok(v) = serde_json::from_str::<Vec<bool>>(&text) {
            exec.node_ever_had_all_tests_pass = v;
        }
    }
    if let Some(text) = blob(conn, session_id, "execute_turns_on_node_with_tests_passing") {
        if let Ok(v) = text.parse::<u8>() {
            exec.turns_on_node_with_tests_passing = v;
        }
    }
    if let Some(text) = blob(conn, session_id, "execute_tests_passing_node") {
        if let Ok(v) = text.parse::<u32>() {
            exec.tests_passing_node = Some(NodeId(v));
        }
    }
    if let Some(text) = blob(conn, session_id, "execute_checkpoint_commits") {
        if let Ok(v) = serde_json::from_str::<Vec<String>>(&text) {
            exec.checkpoint_commits = v;
        }
    }
    // 4.4: retry-rule budgets + pending escalation state.
    if let Some(text) = blob(conn, session_id, "execute_retry_count_this_session") {
        if let Ok(v) = text.parse::<u8>() {
            exec.retry_count_this_session = v;
        }
    }
    if let Some(text) = blob(conn, session_id, "execute_retry_count_per_node") {
        if let Ok(v) = serde_json::from_str::<Vec<(u32, u8)>>(&text) {
            exec.retry_count_per_node = v.into_iter().map(|(id, n)| (NodeId(id), n)).collect();
        }
    }
    if let Some(text) = blob(conn, session_id, "execute_pending_model_escalation") {
        if let Ok(v) = text.parse::<u8>() {
            exec.pending_model_escalation = Some(v);
        }
    }
    if let Some(text) = blob(
        conn,
        session_id,
        "execute_escalation_cooldown_turns_remaining",
    ) {
        if let Ok(v) = text.parse::<u8>() {
            exec.escalation_cooldown_turns_remaining = v;
        }
    }
    // 4.5: plan-anchor drift counter.
    if let Some(text) = blob(conn, session_id, "execute_drift_consecutive_turns") {
        if let Ok(v) = text.parse::<u8>() {
            exec.drift_consecutive_turns = v;
        }
    }
    // 4.6: loop counter + one-shot TECCS request (embedding cache
    // is perf-only and intentionally not restored).
    if let Some(text) = blob(conn, session_id, "execute_consecutive_loop_turns") {
        if let Ok(v) = text.parse::<u8>() {
            exec.consecutive_loop_turns = v;
        }
    }
    if let Some(text) = blob(conn, session_id, "execute_teccs_trigger_requested") {
        if let Ok(v) = text.parse::<bool>() {
            exec.teccs_trigger_requested = v;
        }
    }
    // 4.7: pre-flight failure counts drained from the edit tools.
    if let Some(text) = blob(conn, session_id, "execute_preflight_failure_counts") {
        if let Ok(entries) = serde_json::from_str::<Vec<((String, String), (u8, String))>>(&text) {
            exec.preflight_failure_counts = entries.into_iter().collect();
        }
    }
    // Post-edit guard: a node's stored result counts only when
    // it postdates the last edit of that node's file.
    let edit_turns = last_edit_turns(conn, session_id);
    // Edits applied after the last checkpoint (the common
    // kill/crash case) are missing from the blob; union the
    // trace-derived paths so the completion detector sees them.
    for path in edit_turns.keys() {
        if !exec.session_edited_files.contains(path) {
            exec.session_edited_files.push(path.clone());
        }
    }
    let results: Vec<(NodeId, u32)> = exec
        .last_test_results
        .iter()
        .map(|(id, r)| (*id, r.captured_turn))
        .collect();
    let node_files: HashMap<NodeId, String> =
        state
            .plan_state
            .task_plan_full
            .as_ref()
            .map_or_else(HashMap::new, |plan| {
                plan.nodes
                    .iter()
                    .map(|n| (n.node_id, n.file_path.to_string_lossy().into_owned()))
                    .collect()
            });
    exec.test_after_edit = results
        .into_iter()
        .filter(|(id, captured)| {
            let last_edit = node_files
                .get(id)
                .and_then(|f| edit_turns.get(f).copied())
                .unwrap_or(0);
            *captured >= last_edit
        })
        .map(|(id, _)| id)
        .collect();
    if let Some(plan) = &state.plan_state.task_plan_full {
        exec.current_node_index = plan
            .topological_order
            .iter()
            .position(|id| !exec.completed_node_ids.contains(id))
            .unwrap_or(plan.topological_order.len());
        exec.all_nodes_complete = !plan.nodes.is_empty()
            && plan
                .nodes
                .iter()
                .all(|n| exec.completed_node_ids.contains(&n.node_id));
    }

    // PLAN progress blob.
    if let Some(text) = blob(conn, session_id, "plan_progress") {
        if let Ok(value) = serde_json::from_str::<Value>(&text) {
            if let Some(step) = value
                .get("plan_step")
                .and_then(Value::as_str)
                .and_then(parse_plan_step)
            {
                state.plan_state.plan_step = step;
            }
            state.plan_state.protocol_started = value
                .get("protocol_started")
                .and_then(Value::as_bool)
                .unwrap_or(false)
                || state.plan_state.task_plan_full.is_some();
        }
    }

    // VERIFY state.
    if let Some(text) = blob(conn, session_id, "verify_dde_check_history") {
        if let Ok(history) = serde_json::from_str::<Vec<agent_core::types::DdeCriteria>>(&text) {
            state.verify_state.dde_history = history;
            state.verify_state.last_dde = state.verify_state.dde_history.last().cloned();
        }
    }
    let rejected: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM action_trace WHERE session_id = ?1 \
             AND action_type = 'TASK_COMPLETE_REJECTED'",
            rusqlite::params![session_id.to_string()],
            |r| r.get(0),
        )
        .unwrap_or(0);
    state.verify_state.cycles = u8::try_from(rejected.min(2)).unwrap_or(2);
    state.verify_state.tests_passed = state
        .execute_state
        .last_test_results
        .values()
        .any(|r| r.pass_count > 0 && r.fail_count == 0);
    // Budget: blob tracker, tokens never regress, budget =
    // override or max(blob, config).
    let blob_tracker: Option<BudgetTracker> = blob(conn, session_id, "budget_tracker_state")
        .and_then(|text| serde_json::from_str(&text).ok());
    let mut budget = blob_tracker.unwrap_or_else(|| BudgetTracker {
        task_budget: opts.config_budget,
        tokens_used: 0,
        current_state: agent_core::types::BudgetState::Nominal,
        state_history: Vec::new(),
        circuit_breaker: Default::default(),
    });
    let blob_budget = budget.task_budget;
    budget.tokens_used = budget
        .tokens_used
        .max(u32::try_from(row.tokens_used.max(0)).unwrap_or(u32::MAX));
    budget.task_budget = opts
        .budget_override
        .unwrap_or_else(|| opts.config_budget.max(blob_budget));
    // "Raised" for verifier purposes: an explicit override was
    // given (guide: exhausted blocks unless override/grown), or
    // the effective budget grew past the interrupted tracker's.
    let budget_was_raised = opts.budget_override.is_some() || budget.task_budget > blob_budget;

    // Resume phase: explicit restart wins, then the checkpoint's
    // resume_phase, then the sessions row phase.
    let resume_phase = opts
        .restart_phase
        .or_else(|| row.resume_phase.as_deref().and_then(parse_phase))
        .or_else(|| parse_phase(&row.phase))
        .unwrap_or(Phase::Orient);
    state.current_phase = resume_phase;
    if opts.restart_phase.is_some() {
        state.plan_state.plan_step = PlanStep::Combined;
        state.plan_state.protocol_started = false;
    }

    Ok(ResumedSession {
        state,
        budget,
        budget_was_raised,
        status_before,
        interruption_reason: row.interruption_reason,
        interrupted_at: row.interrupted_at,
        resume_count_before: row.resume_count,
        git_branch: row.git_branch,
        git_commit: row.git_commit,
        last_checkpoint_turn: row.last_checkpoint_turn,
    })
}

/// Stamp the session RESUMED and bump `resume_count` (call after
/// the consistency verifier passes / is confirmed).
pub fn mark_resumed(conn: &Connection, session_id: &SessionId) {
    let now = chrono::Utc::now().timestamp();
    let _ = conn.execute(
        "UPDATE sessions SET status = 'RESUMED', resume_count = resume_count + 1, \
         updated_at = ?1 WHERE session_id = ?2",
        rusqlite::params![now, session_id.to_string()],
    );
}
