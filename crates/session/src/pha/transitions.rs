//! Phase transitions and per-turn persistence (sub-phase 3.1).
//!
//! Every transition finalizes the active `PhaseRecord`, records a
//! `TraceEvent::PhaseTransition`, and updates `sessions.phase`.
//! Every turn start records `TraceEvent::TurnStarted`; turn
//! counters (`total_turns`, `tokens_used`) are persisted after each
//! turn completes so a session is resumable from SQLite alone.

use std::sync::{Arc, Mutex};

use agent_core::trace::{PhaseTransitionReason, TraceEvent};
use agent_core::types::{AgentError, BudgetState, BudgetTracker, Phase, SessionId};
use chrono::Utc;
use rusqlite::Connection;

use super::state::{PhaseRecord, PhaseStateMachine, TransitionReason};

pub(super) fn db_err(error: rusqlite::Error) -> AgentError {
    AgentError::Database {
        message: error.to_string(),
        query: None,
    }
}

/// Current tokens used on the shared budget tracker (poison-tolerant).
pub(super) fn tracker_tokens(budget: &Arc<Mutex<BudgetTracker>>) -> u32 {
    match budget.lock() {
        Ok(tracker) => tracker.tokens_used,
        Err(poisoned) => poisoned.into_inner().tokens_used,
    }
}

/// Re-derive the budget state and record history on change.
pub(super) fn refresh_budget(budget: &Arc<Mutex<BudgetTracker>>, turn_number: u32) -> BudgetState {
    match budget.lock() {
        Ok(mut tracker) => refresh_budget_state(&mut tracker, turn_number),
        Err(poisoned) => refresh_budget_state(&mut poisoned.into_inner(), turn_number),
    }
}

/// Budget consumption percentage (0-100) for the PinnedBuffer.
/// A zero budget reads as 0% unused / 100% used-with-tokens.
pub(super) fn budget_pct(budget: &Arc<Mutex<BudgetTracker>>) -> u8 {
    let (used, total) = match budget.lock() {
        Ok(tracker) => (tracker.tokens_used, tracker.task_budget),
        Err(poisoned) => {
            let tracker = poisoned.into_inner();
            (tracker.tokens_used, tracker.task_budget)
        }
    };
    if total == 0 {
        return if used > 0 { 100 } else { 0 };
    }
    let pct = used.saturating_mul(100) / total;
    u8::try_from(pct.min(100)).unwrap_or(100)
}

/// `sessions.phase` string for a phase (matches the str_enum labels).
pub fn phase_str(phase: Phase) -> &'static str {
    match phase {
        Phase::Orient => "ORIENT",
        Phase::Plan => "PLAN",
        Phase::Execute => "EXECUTE",
        Phase::Verify => "VERIFY",
    }
}

fn to_trace_reason(reason: TransitionReason) -> PhaseTransitionReason {
    match reason {
        TransitionReason::NaturalCompletion => PhaseTransitionReason::NaturalCompletion,
        TransitionReason::TurnLimitReached => PhaseTransitionReason::TurnLimitReached,
        TransitionReason::BudgetPressure => PhaseTransitionReason::BudgetPressure,
        TransitionReason::ValidationFailure => PhaseTransitionReason::ValidationFailed,
        TransitionReason::UserInterruption => PhaseTransitionReason::UserInterruption,
    }
}

/// The phase after `phase` in the canonical sequence (Verify stays).
pub fn next_phase(phase: Phase) -> Phase {
    match phase {
        Phase::Orient => Phase::Plan,
        Phase::Plan => Phase::Execute,
        Phase::Execute => Phase::Verify,
        Phase::Verify => Phase::Verify,
    }
}

/// Execute a transition to `target`: finalize the current record,
/// trace it, update `sessions.phase`, and open the new record.
pub fn execute_transition(
    state: &mut PhaseStateMachine,
    target: Phase,
    reason: TransitionReason,
    conn: &Connection,
) -> Result<(), AgentError> {
    let from = state.current_phase;
    let now = Utc::now();
    let summary = state.output_summary_for(from);
    let turns_used = state.turn_counters.turns_for(from);
    let tokens_used = state.tokens_for_phase(from);
    if let Some(record) = state.phase_history.last_mut() {
        record.exited_at = Some(now);
        record.turns_used = turns_used;
        record.tokens_used = tokens_used;
        record.transition_reason = Some(reason);
        record.output_summary = summary.clone();
    }
    state.tracer.record(TraceEvent::PhaseTransition {
        from_phase: from,
        to_phase: target,
        turns_in_from_phase: u32::from(turns_used),
        tokens_in_from_phase: tokens_used,
        reason: to_trace_reason(reason),
        output_summary: summary,
    })?;
    conn.execute(
        "UPDATE sessions SET phase = ?1, updated_at = ?2 WHERE session_id = ?3",
        rusqlite::params![
            phase_str(target),
            now.timestamp(),
            state.session_id.to_string()
        ],
    )
    .map_err(db_err)?;
    if from == Phase::Orient {
        state.orient_state.active = false;
    }
    state.current_phase = target;
    state.phase_history.push(PhaseRecord {
        phase: target,
        entered_at: now,
        exited_at: None,
        turns_used: 0,
        tokens_used: 0,
        transition_reason: None,
        output_summary: String::new(),
    });
    Ok(())
}

/// Finalize the active phase's record without moving to a new
/// phase (session completion / halt at loop end).
pub fn finalize_current_phase(
    state: &mut PhaseStateMachine,
    reason: TransitionReason,
    conn: &Connection,
) -> Result<(), AgentError> {
    let from = state.current_phase;
    let now = Utc::now();
    let summary = state.output_summary_for(from);
    let turns_used = state.turn_counters.turns_for(from);
    let tokens_used = state.tokens_for_phase(from);
    if let Some(record) = state.phase_history.last_mut() {
        if record.exited_at.is_none() {
            record.exited_at = Some(now);
            record.turns_used = turns_used;
            record.tokens_used = tokens_used;
            record.transition_reason = Some(reason);
            record.output_summary = summary.clone();
        }
    }
    state.tracer.record(TraceEvent::PhaseTransition {
        from_phase: from,
        to_phase: from,
        turns_in_from_phase: u32::from(turns_used),
        tokens_in_from_phase: tokens_used,
        reason: to_trace_reason(reason),
        output_summary: summary,
    })?;
    conn.execute(
        "UPDATE sessions SET phase = ?1, updated_at = ?2 WHERE session_id = ?3",
        rusqlite::params![
            phase_str(from),
            now.timestamp(),
            state.session_id.to_string()
        ],
    )
    .map_err(db_err)?;
    Ok(())
}

/// Record `TurnStarted` for the turn that was just counted.
pub fn record_turn_started(state: &PhaseStateMachine) -> Result<(), AgentError> {
    state.tracer.record(TraceEvent::TurnStarted {
        phase: state.current_phase,
        turn_number: state.turn_counters.total(),
        phase_turn: state.turn_counters.turns_for(state.current_phase),
    })?;
    Ok(())
}

/// Persist per-turn counters into the `sessions` row.
pub fn persist_turn_counters(
    conn: &Connection,
    session_id: &SessionId,
    total_turns: u32,
    tokens_used: u32,
) -> Result<(), AgentError> {
    conn.execute(
        "UPDATE sessions SET total_turns = ?1, tokens_used = ?2, updated_at = ?3 \
         WHERE session_id = ?4",
        rusqlite::params![
            total_turns,
            tokens_used,
            Utc::now().timestamp(),
            session_id.to_string()
        ],
    )
    .map_err(db_err)?;
    Ok(())
}

/// Update `sessions.status` (completion/halt/failure at loop end).
pub fn set_session_status(
    conn: &Connection,
    session_id: &SessionId,
    status: &str,
) -> Result<(), AgentError> {
    conn.execute(
        "UPDATE sessions SET status = ?1, updated_at = ?2 WHERE session_id = ?3",
        rusqlite::params![status, Utc::now().timestamp(), session_id.to_string()],
    )
    .map_err(db_err)?;
    Ok(())
}

/// Budget state from consumption: <60% Nominal, <80% Warning,
/// <100% Critical, otherwise Exhausted (0 budget = Exhausted).
pub fn derive_budget_state(used: u32, budget: u32) -> BudgetState {
    if budget == 0 {
        return BudgetState::Exhausted;
    }
    let percent = used.saturating_mul(100) / budget;
    if percent >= 100 {
        BudgetState::Exhausted
    } else if percent >= 80 {
        BudgetState::Critical
    } else if percent >= 60 {
        BudgetState::Warning
    } else {
        BudgetState::Nominal
    }
}

/// Recompute the tracker's state from its counters; appends to
/// `state_history` when the state changes. Returns the new state.
pub fn refresh_budget_state(tracker: &mut BudgetTracker, turn_number: u32) -> BudgetState {
    let next = derive_budget_state(tracker.tokens_used, tracker.task_budget);
    if next != tracker.current_state {
        tracker.current_state = next;
        tracker.state_history.push((next, turn_number));
    }
    tracker.current_state
}

/// Orphan protection: sessions still RUNNING with no update for
/// more than 60 seconds belong to a dead process — move them to
/// HALTED. Returns the halted session ids (the interruption note).
pub fn halt_orphan_sessions(conn: &Connection) -> Result<Vec<String>, AgentError> {
    let now = Utc::now().timestamp();
    let cutoff = now - 60;
    let mut stmt = conn
        .prepare(
            "SELECT session_id FROM sessions \
             WHERE status = 'RUNNING' AND updated_at < ?1",
        )
        .map_err(db_err)?;
    let rows = stmt
        .query_map(rusqlite::params![cutoff], |row| row.get::<_, String>(0))
        .map_err(db_err)?;
    let mut halted = Vec::new();
    for row in rows {
        halted.push(row.map_err(db_err)?);
    }
    drop(stmt);
    for session_id in &halted {
        conn.execute(
            "UPDATE sessions SET status = 'HALTED', updated_at = ?1 WHERE session_id = ?2",
            rusqlite::params![now, session_id],
        )
        .map_err(db_err)?;
    }
    Ok(halted)
}
