//! The session main loop (sub-phase 3.1): repeatedly builds the
//! phase request, executes one turn (increment-at-start), processes
//! the response, applies transitions, and checks the budget until
//! completion, exhaustion, failure, or interruption.

use std::collections::HashMap;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

use agent_core::types::{BudgetState, BudgetTracker, Phase};
use rusqlite::Connection;
use tools::ToolContext;

use crate::ollama::llm::{ChatMessage, LLMClient};
use crate::toolcall::{run_turn, Dispatcher};

use super::context::{assemble, build_plan_request, BudgetPin};
use super::extract::{extract_task_plan, fallback_task_plan};
use super::plan_store::{compute_dfpep, maybe_checkpoint, store_plan};
use super::runners::{run_plan_turn, scan_new_messages};
use super::state::{PhaseStateMachine, TransitionReason};
use super::transitions::{
    budget_pct, execute_transition, finalize_current_phase, persist_turn_counters,
    record_turn_started, refresh_budget, set_session_status, tracker_tokens,
};
use super::{LoopResult, SessionLoopParams};

/// Run the session to a terminal `LoopResult`, mutating `state`
/// throughout. Session status in SQLite is set before returning.
pub async fn run_session(
    state: &mut PhaseStateMachine,
    conn: &Connection,
    client: &Arc<LLMClient>,
    dispatcher: &Dispatcher,
    tool_ctx: &ToolContext,
    budget: &Arc<Mutex<BudgetTracker>>,
    params: &SessionLoopParams,
) -> LoopResult {
    let mut histories: HashMap<Phase, Vec<ChatMessage>> = HashMap::new();
    let mut plan_dfpep: Option<String> = None;

    let finish = |state: &PhaseStateMachine, status: &str| {
        let _ = set_session_status(conn, &state.session_id, status);
    };

    loop {
        // Step 1: termination checks.
        if params.cancel.load(Ordering::SeqCst) {
            let _ = finalize_current_phase(state, TransitionReason::UserInterruption, conn);
            finish(state, "HALTED");
            return LoopResult::Interrupted;
        }
        let turn_number_peek = state.turn_counters.total();
        if refresh_budget(budget, turn_number_peek) == BudgetState::Exhausted {
            let _ = finalize_current_phase(state, TransitionReason::BudgetPressure, conn);
            finish(state, "HALTED");
            return LoopResult::BudgetExhausted;
        }

        // Step 2: turn-limit check (before incrementing).
        if state.at_turn_limit() {
            match state.current_phase {
                Phase::Orient => {
                    if state.orient_state.task_plan.is_none() {
                        state.orient_state.task_plan = Some(fallback_task_plan(
                            state.session_id,
                            state.task_description(),
                        ));
                    }
                    plan_dfpep = compute_dfpep(state, conn, params);
                    if execute_transition(
                        state,
                        Phase::Plan,
                        TransitionReason::TurnLimitReached,
                        conn,
                    )
                    .is_err()
                    {
                        finish(state, "FAILED");
                        return LoopResult::Failed;
                    }
                    continue;
                }
                Phase::Plan => {
                    // Structured output produced no plan within the
                    // turn limit: PLAN failure is not recoverable.
                    let _ = execute_transition(
                        state,
                        Phase::Execute,
                        TransitionReason::ValidationFailure,
                        conn,
                    );
                    finish(state, "FAILED");
                    return LoopResult::Failed;
                }
                Phase::Execute => {
                    if execute_transition(
                        state,
                        Phase::Verify,
                        TransitionReason::TurnLimitReached,
                        conn,
                    )
                    .is_err()
                    {
                        finish(state, "FAILED");
                        return LoopResult::Failed;
                    }
                    continue;
                }
                Phase::Verify => {
                    let _ = finalize_current_phase(state, TransitionReason::TurnLimitReached, conn);
                    finish(state, "HALTED");
                    return LoopResult::Halted;
                }
            }
        }

        // Step 3: increment-at-start + trace.
        let phase = state.current_phase;
        state.turn_counters.increment(phase);
        let turn_number = state.turn_counters.total();
        tool_ctx.turn.store(turn_number, Ordering::SeqCst);
        if record_turn_started(state).is_err() {
            finish(state, "FAILED");
            return LoopResult::Failed;
        }
        let tokens_before = tracker_tokens(budget);

        // Step 4: per-turn assembly (sub-phase 3.2). Histories hold
        // within-phase turn messages only; the System message and
        // task context are rebuilt every turn by the assembler.
        // `assembled` = 2-message prefix + (possibly trimmed) turn
        // history; run_turn appends to it, and the tail beyond the
        // prefix is stored back as the phase history.
        let pin = BudgetPin {
            state: refresh_budget(budget, turn_number),
            pct_used: budget_pct(budget),
        };
        let history = histories.entry(phase).or_default();
        let (mut assembled, _estimate) =
            assemble(state, history, &pin, plan_dfpep.as_deref(), None);
        let scan_start = assembled.len() - 2;

        // Steps 5-7: execute the turn and check transitions.
        let turn_failed = match phase {
            Phase::Plan => {
                let request = build_plan_request(state, assembled);
                state.plan_state.structured_attempts += 1;
                match run_plan_turn(client, request, params.plan_max_corrections).await {
                    Ok(outcome) => {
                        state.record_tokens(phase, outcome.tokens);
                        state.plan_state.correction_attempts = outcome.corrections;
                        match outcome.plan {
                            Some(plan) => {
                                state.plan_state.validated_edit_plan = Some(plan);
                                let store_failed =
                                    state.plan_state.validated_edit_plan.as_ref().is_none_or(
                                        |stored| store_plan(conn, state, stored).is_err(),
                                    );
                                if store_failed {
                                    true
                                } else {
                                    execute_transition(
                                        state,
                                        Phase::Execute,
                                        TransitionReason::NaturalCompletion,
                                        conn,
                                    )
                                    .is_err()
                                }
                            }
                            None => false, // retry next PLAN turn / limit handling
                        }
                    }
                    Err(_error) => true,
                }
            }
            Phase::Orient => {
                match run_turn(
                    client,
                    dispatcher,
                    tool_ctx,
                    &mut assembled,
                    phase,
                    turn_number,
                    params.max_rounds,
                    params.max_content_chars,
                )
                .await
                {
                    Ok(outcome) => {
                        *history = assembled[2..].to_vec();
                        match extract_task_plan(
                            &outcome.text,
                            state.session_id,
                            state.task_description(),
                        ) {
                            Some(plan) => {
                                state.orient_state.task_plan = Some(plan);
                                plan_dfpep = compute_dfpep(state, conn, params);
                                execute_transition(
                                    state,
                                    Phase::Plan,
                                    TransitionReason::NaturalCompletion,
                                    conn,
                                )
                                .is_err()
                            }
                            None => {
                                if !state.at_turn_limit() {
                                    history.push(ChatMessage::user(
                                        "No TaskPlan could be extracted from that response. \
                                         Please output your TaskPlan as a JSON code block with \
                                         target_entities, dependency_entities, test_coverage, \
                                         risk_flags, and estimated_complexity."
                                            .to_string(),
                                    ));
                                }
                                false
                            }
                        }
                    }
                    Err(_error) => true,
                }
            }
            Phase::Execute => {
                match run_turn(
                    client,
                    dispatcher,
                    tool_ctx,
                    &mut assembled,
                    phase,
                    turn_number,
                    params.max_rounds,
                    params.max_content_chars,
                )
                .await
                {
                    Ok(outcome) => {
                        *history = assembled[2..].to_vec();
                        let scan = scan_new_messages(&history[scan_start..]);
                        for file in &scan.edited_files {
                            if !state.verify_state.edited_files.contains(file) {
                                state.verify_state.edited_files.push(file.clone());
                            }
                        }
                        if scan.tests_passed {
                            state.verify_state.tests_passed = true;
                        }
                        // Node progression (MVP): an edit this turn
                        // with passing tests completes the node.
                        let order_len = state
                            .plan_state
                            .validated_edit_plan
                            .as_ref()
                            .map_or(0, |plan| plan.topological_order.len());
                        if !scan.edited_files.is_empty()
                            && state.verify_state.tests_passed
                            && state.execute_state.current_node_index < order_len
                        {
                            state.execute_state.current_node_index += 1;
                            state.execute_state.completed_nodes += 1;
                        }
                        maybe_checkpoint(state, params.checkpoint_interval_turns);
                        if outcome.task_complete
                            || (order_len > 0 && state.execute_state.completed_nodes >= order_len)
                        {
                            execute_transition(
                                state,
                                Phase::Verify,
                                TransitionReason::NaturalCompletion,
                                conn,
                            )
                            .is_err()
                        } else {
                            false
                        }
                    }
                    Err(_error) => true,
                }
            }
            Phase::Verify => {
                match run_turn(
                    client,
                    dispatcher,
                    tool_ctx,
                    &mut assembled,
                    phase,
                    turn_number,
                    params.max_rounds,
                    params.max_content_chars,
                )
                .await
                {
                    Ok(outcome) => {
                        if outcome.task_complete {
                            let summary = if outcome.text.trim().is_empty() {
                                "task_complete accepted".to_string()
                            } else {
                                outcome.text.clone()
                            };
                            state.verify_state.completion_summary = Some(summary);
                            if finalize_current_phase(
                                state,
                                TransitionReason::NaturalCompletion,
                                conn,
                            )
                            .is_err()
                            {
                                true
                            } else {
                                let _ = persist_turn_counters(
                                    conn,
                                    &state.session_id,
                                    state.turn_counters.total(),
                                    tracker_tokens(budget),
                                );
                                finish(state, "COMPLETED");
                                return LoopResult::TaskComplete;
                            }
                        } else {
                            *history = assembled[2..].to_vec();
                            let scan = scan_new_messages(&history[scan_start..]);
                            if scan.task_complete_attempted && state.verify_state.cycles < 2 {
                                state.verify_state.cycles += 1;
                                if let Some(exec_history) = histories.get_mut(&Phase::Execute) {
                                    exec_history.push(ChatMessage::user(
                                        "task_complete was rejected in VERIFY: unmet criteria. \
                                         Fix the remaining issues, run the tests again, and \
                                         call task_complete when they pass."
                                            .to_string(),
                                    ));
                                }
                                execute_transition(
                                    state,
                                    Phase::Execute,
                                    TransitionReason::ValidationFailure,
                                    conn,
                                )
                                .is_err()
                            } else {
                                false
                            }
                        }
                    }
                    Err(_error) => true,
                }
            }
        };

        // Token accounting for non-PLAN phases comes from the
        // shared BudgetTracker (credited by LLMClient per call);
        // PLAN records its structured-call tokens directly above.
        let tokens_after = tracker_tokens(budget);
        if phase != Phase::Plan {
            state.record_tokens(phase, tokens_after.saturating_sub(tokens_before));
        }

        if turn_failed {
            finish(state, "FAILED");
            return LoopResult::Failed;
        }

        // Step 8: persist counters, then budget state outcome.
        let _ = persist_turn_counters(
            conn,
            &state.session_id,
            state.turn_counters.total(),
            tokens_after,
        );
        match refresh_budget(budget, turn_number) {
            BudgetState::Exhausted => {
                let _ = finalize_current_phase(state, TransitionReason::BudgetPressure, conn);
                finish(state, "HALTED");
                return LoopResult::BudgetExhausted;
            }
            BudgetState::Critical if state.current_phase == Phase::Execute => {
                let _ = execute_transition(
                    state,
                    Phase::Verify,
                    TransitionReason::BudgetPressure,
                    conn,
                );
            }
            _ => {}
        }
        // Step 9: loop.
    }
}
