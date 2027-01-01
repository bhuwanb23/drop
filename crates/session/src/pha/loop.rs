//! The session main loop (sub-phase 3.1): repeatedly builds the
//! phase request, executes one turn (increment-at-start), processes
//! the response, applies transitions, and checks the budget until
//! completion, exhaustion, failure, or interruption.

use std::collections::HashMap;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

use agent_core::trace::{StateUpdate, TraceEvent};
use agent_core::types::{BudgetState, BudgetTracker, NodeId, Phase};
use rusqlite::Connection;
use tools::ToolContext;

use crate::ollama::llm::{ChatMessage, LLMClient};
use crate::toolcall::Dispatcher;

use super::checkpoint;
use super::context::{assemble_with_conn, BudgetPin};
use super::execute;
use super::extract::{fallback_task_plan, quality_score};
use super::orient;
use super::plan_store::compute_dfpep;
use super::plan_turn;
use super::sim::context::{apply_trim, build_sim_inputs};
use super::sim::types::{
    CheckResult, CheckpointTrigger, ContextModification, SIMContext, SimOutcome,
};
use super::state::{PhaseStateMachine, TransitionReason};
use super::transitions::{
    budget_pct, execute_transition, finalize_current_phase, persist_turn_counters,
    record_turn_started, refresh_budget, set_session_status, tracker_tokens,
};
use super::verify;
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
    run_session_seeded(
        state,
        conn,
        client,
        dispatcher,
        tool_ctx,
        budget,
        params,
        HashMap::new(),
    )
    .await
}

/// Like [`run_session`] but with pre-populated conversation
/// histories (resume, sub-phase 3.8): the replayed messages for
/// the resume phase are seeded so the reconstructed trajectory
/// continues seamlessly. Turn counters in `state` are already
/// cumulative, so phase limits remain enforced across resumes.
#[allow(clippy::too_many_arguments)]
pub async fn run_session_seeded(
    state: &mut PhaseStateMachine,
    conn: &Connection,
    client: &Arc<LLMClient>,
    dispatcher: &Dispatcher,
    tool_ctx: &ToolContext,
    budget: &Arc<Mutex<BudgetTracker>>,
    params: &SessionLoopParams,
    seed: HashMap<Phase, Vec<ChatMessage>>,
) -> LoopResult {
    let mut histories: HashMap<Phase, Vec<ChatMessage>> = seed;
    let mut plan_dfpep: Option<String> = None;
    let mut checkpoint_phase: Option<Phase> = None;
    let mut prev_budget_state: Option<BudgetState> = None;
    let mut budget_adopted = false;

    let finish = |state: &PhaseStateMachine, status: &str| {
        let _ = set_session_status(conn, &state.session_id, status);
    };

    loop {
        // Step 1: termination checks.
        if params.cancel.load(Ordering::SeqCst) {
            checkpoint::write_checkpoint(
                state,
                conn,
                budget,
                checkpoint::CheckpointReason::Interruption,
            );
            checkpoint::mark_interrupted(conn, &state.session_id.to_string(), "USER_CTRL_C");
            let _ = finalize_current_phase(state, TransitionReason::UserInterruption, conn);
            finish(state, "HALTED");
            return LoopResult::Interrupted;
        }
        let turn_number_peek = state.turn_counters.total();
        if refresh_budget(budget, turn_number_peek) == BudgetState::Exhausted {
            checkpoint::write_checkpoint(
                state,
                conn,
                budget,
                checkpoint::CheckpointReason::BudgetExhausted,
            );
            checkpoint::mark_interrupted(conn, &state.session_id.to_string(), "BUDGET_EXHAUSTED");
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
                    if !state.orient_state.schema_tables_seen.is_empty() {
                        if let Some(plan) = &mut state.orient_state.task_plan {
                            plan.has_database_changes = true;
                        }
                    }
                    if let Some(plan) = state.orient_state.task_plan.clone() {
                        let quality = quality_score(conn, &plan, plan.extraction_strategy);
                        let strategy = plan.extraction_strategy;
                        let _ = state.tracer.record(TraceEvent::OrientComplete {
                            task_plan: plan,
                            extraction_strategy: strategy,
                            quality_score: quality,
                            turns_used: u32::from(state.turn_counters.turns_for(Phase::Orient)),
                            total_tool_calls: state.orient_state.total_tool_calls,
                            forced_completion: true,
                        });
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
                    return match verify::assess_forced_completion(
                        state,
                        conn,
                        budget,
                        &tool_ctx.project_root,
                    ) {
                        LoopResult::PartialComplete => {
                            let _ = finalize_current_phase(
                                state,
                                TransitionReason::TurnLimitReached,
                                conn,
                            );
                            finish(state, "COMPLETED");
                            LoopResult::PartialComplete
                        }
                        _ => {
                            let _ = finalize_current_phase(
                                state,
                                TransitionReason::TurnLimitReached,
                                conn,
                            );
                            finish(state, "HALTED");
                            LoopResult::Halted
                        }
                    };
                }
            }
        }

        // Sub-phase 3.8: checkpoint on phase change (the phase
        // settled by Step-2 / the previous arm's transition).
        if checkpoint_phase.is_some() && checkpoint_phase != Some(state.current_phase) {
            checkpoint::write_checkpoint(
                state,
                conn,
                budget,
                checkpoint::CheckpointReason::PhaseTransition,
            );
            params
                .sim_runner
                .note_checkpoint(state.turn_counters.total());
        }
        checkpoint_phase = Some(state.current_phase);

        // Step 3: increment-at-start + trace.
        let phase = state.current_phase;
        state.turn_counters.increment(phase);
        let turn_number = state.turn_counters.total();
        tool_ctx.turn.store(turn_number, Ordering::SeqCst);
        // 4.2: keep the tracer's row turn in sync (its Arc is
        // separate from the tool context's at several call sites).
        state.tracer.set_turn(turn_number);
        if record_turn_started(state).is_err() {
            finish(state, "FAILED");
            return LoopResult::Failed;
        }
        let tokens_before = tracker_tokens(budget);

        // Sub-phase 3.9: on the first EXECUTE iteration, adopt the
        // plan token budget into the tracker (replacing the
        // fresh-run u32::MAX placeholder; user-approved behavior
        // change) and announce initial TDG progress.
        if phase == Phase::Execute && !budget_adopted {
            budget_adopted = true;
            let plan_budget = state
                .plan_state
                .task_plan_full
                .as_ref()
                .map(|plan| plan.token_budget);
            if let Some(plan_budget) = plan_budget {
                if plan_budget > 0 {
                    // Adopt only over the fresh-run u32::MAX
                    // placeholder; an explicit/resumed tracker
                    // budget (e.g. --budget-override) wins.
                    match budget.lock() {
                        Ok(mut tracker) => {
                            if tracker.task_budget == u32::MAX {
                                tracker.task_budget = plan_budget;
                            }
                        }
                        Err(poisoned) => {
                            let mut tracker = poisoned.into_inner();
                            if tracker.task_budget == u32::MAX {
                                tracker.task_budget = plan_budget;
                            }
                        }
                    }
                }
            }
            send_tdg_progress(state);
        }

        // Step 3.5 (sub-phase 4.1): SIM pipeline on EXECUTE turns.
        // Runs after the turn increment + budget adoption, before
        // assembly. BlockThisTurn skips assembly/model call this
        // iteration (the turn was already counted above, so phase
        // limits still bind — a permanently-blocking check degrades
        // to forced transition/halt, never an infinite loop).
        // VERIFY-phase SIM (Layer 6 exception) is out of 4.1 scope.
        let mut sim_mods: Vec<ContextModification> = Vec::new();
        let mut sim_blocked = false;
        if phase == Phase::Execute {
            if let (Some(task_plan), Some(orient_plan)) = (
                state.plan_state.task_plan_full.as_ref(),
                state.orient_state.task_plan.as_ref(),
            ) {
                let history = histories.entry(phase).or_default();
                let budget_snapshot = match budget.lock() {
                    Ok(tracker) => tracker.clone(),
                    Err(poisoned) => poisoned.into_inner().clone(),
                };
                let inputs = build_sim_inputs(
                    state,
                    conn,
                    history,
                    params.sim_runner.mlld_config().window_turns,
                );
                // 4.6: fill missing query embeddings loop-side
                // (fastembed only; detector never embeds).
                {
                    let queries: Vec<String> = inputs
                        .loop_window
                        .iter()
                        .filter_map(|r| r.query.clone())
                        .collect();
                    crate::pha::sim::context::ensure_embeddings(
                        params.embedding_provider.as_deref(),
                        &mut state.execute_state.loop_embedding_cache,
                        &queries,
                    );
                }
                // 4.7: drain pre-flight records recorded by the
                // edit tools since the last SIM step. Blocked
                // bumps the per-(path, kind) failure counter; an
                // applied edit resets that file's counters. The
                // worst repeat (count >= 2) feeds Layer 5.
                let preflight_repeat = {
                    use crate::pha::sim::preflight::PreflightOutcomeKind;
                    let counts = &mut state.execute_state.preflight_failure_counts;
                    for record in params.preflight_gate.drain_records() {
                        match record.outcome {
                            PreflightOutcomeKind::Blocked => {
                                let entry = counts
                                    .entry((record.path.clone(), record.error_type.clone()))
                                    .or_insert((0, String::new()));
                                entry.0 = entry.0.saturating_add(1);
                                entry.1 = record.detail.clone();
                            }
                            PreflightOutcomeKind::Applied | PreflightOutcomeKind::WarnApplied => {
                                counts.retain(|(p, _), _| p != &record.path);
                            }
                        }
                    }
                    counts
                        .iter()
                        .filter(|(_, (count, _))| *count >= 2)
                        .max_by_key(|(_, (count, _))| *count)
                        .map(|((path, kind), (count, detail))| {
                            crate::pha::sim::types::PreflightRepeat {
                                path: path.clone(),
                                error_type: kind.clone(),
                                count: *count,
                                detail: detail.clone(),
                            }
                        })
                };
                let session_id_string = state.session_id.to_string();
                if let Some(readcache) = dispatcher.read_cache() {
                    let ctx = SIMContext {
                        session_id: &session_id_string,
                        current_phase: phase,
                        turn_number,
                        total_turns: state.turn_counters.total(),
                        task_plan,
                        current_node_index: state.execute_state.current_node_index,
                        completed_node_ids: &state.execute_state.completed_node_ids,
                        conversation_history: history,
                        last_tool_calls: &inputs.last_tool_calls,
                        last_model_response: inputs.last_model_response.as_deref(),
                        budget_tracker: &budget_snapshot,
                        last_test_results: &state.execute_state.last_test_results,
                        readcache: &readcache,
                        action_trace_recent: &inputs.action_trace_recent,
                        last_checkpoint_turn: params.sim_runner.last_checkpoint_turn(),
                        checkpoint_interval: params.sim_runner.checkpoint_interval(),
                        orient_task_plan: orient_plan,
                        last_pevg_result: match (
                            state.execute_state.last_pevg_score,
                            state.execute_state.last_pevg_state,
                        ) {
                            (Some(score), Some(pevg_state)) => Some(
                                crate::pha::sim::pevg::PevgEstimate::restored(score, pevg_state),
                            ),
                            _ => None,
                        },
                        consecutive_no_progress_turns: state
                            .execute_state
                            .consecutive_no_progress_turns,
                        session_edited_files: &state.execute_state.session_edited_files,
                        second_to_last_pevg_score: state.execute_state.second_to_last_pevg_score,
                        last_attribution: state.execute_state.last_attribution,
                        node_ever_had_all_tests_pass: &state
                            .execute_state
                            .node_ever_had_all_tests_pass,
                        turns_on_node_with_tests_passing: state
                            .execute_state
                            .turns_on_node_with_tests_passing,
                        current_tier: state
                            .execute_state
                            .pending_model_escalation
                            .unwrap_or(crate::pha::sim::retry::NORMAL_EXECUTE_TIER),
                        retry_count_this_node: task_plan
                            .topological_order
                            .get(state.execute_state.current_node_index)
                            .and_then(|id| state.execute_state.retry_count_per_node.get(id))
                            .copied()
                            .unwrap_or(0),
                        retry_count_this_session: state.execute_state.retry_count_this_session,
                        drift_consecutive_turns: state.execute_state.drift_consecutive_turns,
                        loop_window: &inputs.loop_window,
                        consecutive_loop_turns: state.execute_state.consecutive_loop_turns,
                        teccs_trigger_requested: state.execute_state.teccs_trigger_requested,
                        embedding_cache: &state.execute_state.loop_embedding_cache,
                        preflight_repeat,
                    };
                    let verdict = params.sim_runner.run(&ctx);
                    // Snapshot before state mutation below (ctx
                    // borrows state refs; the 4.3 Checkpoint arm
                    // needs the previous-turn score afterwards).
                    let prev_pevg_score = ctx.last_pevg_result.as_ref().map_or(0.0, |p| p.score);
                    let esc_from_tier = ctx.current_tier;
                    let drift_before = ctx.drift_consecutive_turns;
                    let loop_before = ctx.consecutive_loop_turns;
                    let teccs_requested_before = ctx.teccs_trigger_requested;
                    // 4.3 TECCS bookkeeping (before the 4.2 update
                    // overwrites last_pevg_score): shift the PEVG
                    // history, refresh the turns-passing counter
                    // from the snapshot entering this turn, and mark
                    // node-ever-passed when Trigger 2 fired.
                    state.execute_state.second_to_last_pevg_score =
                        state.execute_state.last_pevg_score;
                    {
                        let exec = &mut state.execute_state;
                        let current_node = task_plan
                            .topological_order
                            .get(exec.current_node_index)
                            .copied();
                        let all_pass = current_node.is_some_and(|id| {
                            exec.last_test_results
                                .get(&id)
                                .is_some_and(|r| r.fail_count == 0 && r.pass_count >= 1)
                        });
                        if all_pass {
                            if exec.tests_passing_node == current_node {
                                exec.turns_on_node_with_tests_passing =
                                    exec.turns_on_node_with_tests_passing.saturating_add(1);
                            } else {
                                exec.turns_on_node_with_tests_passing = 1;
                                exec.tests_passing_node = current_node;
                            }
                        } else {
                            exec.turns_on_node_with_tests_passing = 0;
                            exec.tests_passing_node = None;
                        }
                        if let Some(CheckResult::Checkpoint {
                            trigger: CheckpointTrigger::AllTestsPass { .. },
                            ..
                        }) = verdict.layer_results.first()
                        {
                            let idx = exec.current_node_index;
                            if exec.node_ever_had_all_tests_pass.len() <= idx {
                                exec.node_ever_had_all_tests_pass.resize(idx + 1, false);
                            }
                            exec.node_ever_had_all_tests_pass[idx] = true;
                        }
                    }
                    // 4.2: persist the PEVG streak/score/state and the
                    // failure attribution for the next turn's ctx and
                    // for checkpoint/resume round-trips.
                    if let Some(pevg) = &verdict.pevg {
                        state.execute_state.consecutive_no_progress_turns =
                            if pevg.forward_this_turn {
                                0
                            } else {
                                state
                                    .execute_state
                                    .consecutive_no_progress_turns
                                    .saturating_add(1)
                            };
                        state.execute_state.last_pevg_score = Some(pevg.score);
                        state.execute_state.last_pevg_state = Some(pevg.state);
                    }
                    state.execute_state.last_attribution = verdict.attribution;
                    // 4.4 retry rule (FLAE LAYER_2 escalation):
                    // apply the outcome loop-side — increment the
                    // retry budgets, arm the pending tier for this
                    // turn's model call, record the trace event.
                    // A Block preempts: no counts, no escalation.
                    if verdict.overall != SimOutcome::BlockThisTurn {
                        if let Some(to_tier) =
                            verdict.context_modifications.iter().find_map(|m| match m {
                                ContextModification::EscalateModelTier(t) => Some(*t),
                                _ => None,
                            })
                        {
                            let node_id = task_plan
                                .topological_order
                                .get(state.execute_state.current_node_index)
                                .copied();
                            let exec = &mut state.execute_state;
                            exec.retry_count_this_session =
                                exec.retry_count_this_session.saturating_add(1);
                            let node_count = match node_id {
                                Some(id) => {
                                    let c = exec.retry_count_per_node.entry(id).or_insert(0);
                                    *c = c.saturating_add(1);
                                    *c
                                }
                                None => 0,
                            };
                            exec.pending_model_escalation = Some(to_tier);
                            exec.escalation_cooldown_turns_remaining = params
                                .sim_runner
                                .retry_policy()
                                .cooldown_turns_after_escalation;
                            let session_count = exec.retry_count_this_session;
                            let _ = state.tracer.record(TraceEvent::ModelTierEscalation {
                                session_id: state.session_id,
                                turn_number,
                                from_tier: esc_from_tier,
                                to_tier,
                                attribution: verdict
                                    .attribution
                                    .unwrap_or(crate::pha::sim::types::FailureLayer::Layer2)
                                    .as_str()
                                    .to_string(),
                                pevg_at_escalation: verdict
                                    .pevg
                                    .as_ref()
                                    .map_or(prev_pevg_score, |p| p.score),
                                retry_count_this_node: node_count,
                                retry_count_this_session: session_count,
                            });
                        }
                    }
                    // 4.5 Plan Anchor (Layer 3 drift): persist the
                    // consecutive-drift counter loop-side. Drift
                    // fired iff layer 3 (index 2) Warned/Blocked;
                    // a layer-3 Pass resets the counter; Skipped
                    // (budget / not-applicable / hard short-circuit)
                    // leaves it unchanged. At the configured rung
                    // the loop trims history and records it —
                    // unless the turn is Blocked (no trim then).
                    {
                        let l3 = verdict.layer_results.get(2);
                        let drift_fired = matches!(
                            l3,
                            Some(
                                crate::pha::sim::types::CheckResult::Warn { .. }
                                    | crate::pha::sim::types::CheckResult::Block { .. }
                            )
                        );
                        if drift_fired {
                            let effective = drift_before.saturating_add(1);
                            state.execute_state.drift_consecutive_turns = effective;
                            let anchor_cfg = params.sim_runner.anchor_config();
                            if verdict.overall != SimOutcome::BlockThisTurn
                                && anchor_cfg.trim_enabled()
                                && effective >= anchor_cfg.trim_after_turns
                            {
                                let removed =
                                    apply_trim(history, usize::from(anchor_cfg.trim_messages));
                                if removed > 0 {
                                    let _ = state.tracer.record(TraceEvent::ContextTrimmed {
                                        session_id: state.session_id,
                                        turn_number,
                                        messages_removed: removed as u32,
                                        drift_consecutive_turns: effective,
                                        reason: "plan drift persisted (Layer 3)".to_string(),
                                    });
                                }
                            }
                        } else if matches!(l3, Some(crate::pha::sim::types::CheckResult::Pass)) {
                            state.execute_state.drift_consecutive_turns = 0;
                        }
                    }
                    // 4.6 MLLD (Layer 4 loop): persist the
                    // consecutive-loop counter from the sidecar
                    // (LOW findings count even though they Pass);
                    // an edit-revert arms TECCS's one-shot
                    // checkpoint for next turn. A clean Layer-4
                    // Pass resets; Skipped leaves unchanged. The
                    // arming flag is consumed after the turn it
                    // entered with (TECCS fired by construction).
                    {
                        // Consume the entering one-shot first, then
                        // apply this turn's fresh arming (if any).
                        if teccs_requested_before {
                            state.execute_state.teccs_trigger_requested = false;
                        }
                        if let Some(signal) = verdict.loop_signal.as_ref() {
                            state.execute_state.consecutive_loop_turns =
                                loop_before.saturating_add(1);
                            if signal.edit_revert {
                                state.execute_state.teccs_trigger_requested = true;
                            }
                        } else if matches!(
                            verdict.layer_results.get(3),
                            Some(crate::pha::sim::types::CheckResult::Pass)
                        ) {
                            state.execute_state.consecutive_loop_turns = 0;
                        }
                    }
                    match verdict.overall {
                        SimOutcome::BlockThisTurn => {
                            if let Some(instruction) = verdict.blocked_instruction() {
                                history.push(ChatMessage::user(format!(
                                    "[SYSTEM NOTE] {instruction}"
                                )));
                            }
                            sim_blocked = true;
                        }
                        SimOutcome::Checkpoint => {
                            // 4.3 TECCS: durable git commit of the
                            // edited files first (best-effort), then
                            // the SQLite checkpoint with detail.
                            let detail = match verdict.layer_results.first() {
                                Some(CheckResult::Checkpoint {
                                    description,
                                    trigger,
                                    frozen_solution_detected,
                                }) => {
                                    let node = task_plan
                                        .topological_order
                                        .get(state.execute_state.current_node_index)
                                        .and_then(|id| {
                                            task_plan.nodes.iter().find(|n| n.node_id == *id)
                                        });
                                    let node_name = node.map_or_else(
                                        || "(none)".to_string(),
                                        |n| {
                                            if n.qualified_name.is_empty() {
                                                n.entity_name.clone()
                                            } else {
                                                n.qualified_name.clone()
                                            }
                                        },
                                    );
                                    let (pass, total) = node.map_or((0, 0), |n| {
                                        state
                                            .execute_state
                                            .last_test_results
                                            .get(&n.node_id)
                                            .map_or((0, 0), |r| {
                                                (
                                                    r.pass_count,
                                                    r.pass_count + r.fail_count + r.skip_count,
                                                )
                                            })
                                    });
                                    let prev_pevg = prev_pevg_score;
                                    let session8: String =
                                        state.session_id.to_string().chars().take(8).collect();
                                    let message = format!(
                                        "chore(agent-checkpoint): {description}\n\nSession: {session8}\nTurn: {turn_number}\nNode: {node_name}\nPEVG: {prev_pevg:.2}\nTests: {pass}/{total}"
                                    );
                                    if let Some(hash) = super::git_checkpoint::git_checkpoint(
                                        &tool_ctx.project_root,
                                        &state.execute_state.session_edited_files,
                                        &message,
                                    ) {
                                        state.execute_state.checkpoint_commits.push(hash.clone());
                                        state.execute_state.session_commits.push(hash);
                                    }
                                    Some(checkpoint::CheckpointDetail {
                                        description: description.clone(),
                                        trigger_reason: trigger.as_str().to_string(),
                                        pevg_at_checkpoint: prev_pevg,
                                        frozen_solution_detected: *frozen_solution_detected,
                                    })
                                }
                                _ => None,
                            };
                            checkpoint::write_checkpoint_detailed(
                                state,
                                conn,
                                budget,
                                checkpoint::CheckpointReason::Sim,
                                detail,
                            );
                            params.sim_runner.note_checkpoint(turn_number);
                            sim_mods = verdict.context_modifications;
                        }
                        SimOutcome::ProceedWithModification => {
                            for m in &verdict.context_modifications {
                                if let ContextModification::TrimHistory(n) = m {
                                    apply_trim(history, *n);
                                }
                            }
                            sim_mods = verdict.context_modifications;
                        }
                        SimOutcome::Proceed => {}
                    }
                }
            }
        }
        if sim_blocked {
            continue;
        }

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
        // Sub-phase 3.8: checkpoint when budget enters CRITICAL.
        if pin.state == BudgetState::Critical && prev_budget_state != Some(BudgetState::Critical) {
            checkpoint::write_checkpoint(
                state,
                conn,
                budget,
                checkpoint::CheckpointReason::BudgetCritical,
            );
            params
                .sim_runner
                .note_checkpoint(state.turn_counters.total());
        }
        prev_budget_state = Some(pin.state);
        // Sub-phase 3.9: live token accounting (TUI gauge / CI sink).
        let tracker_total = match budget.lock() {
            Ok(tracker) => tracker.task_budget,
            Err(poisoned) => poisoned.into_inner().task_budget,
        };
        state.tracer.send_state(StateUpdate::TokensConsumed {
            used: tracker_tokens(budget),
            total: tracker_total,
            state: pin.state,
        });
        let history = histories.entry(phase).or_default();
        let (mut assembled, _estimate) = assemble_with_conn(
            state,
            conn,
            history,
            &pin,
            plan_dfpep.as_deref(),
            None,
            Some(&tool_ctx.project_root),
            &sim_mods,
        );
        let scan_start = assembled.len() - 2;

        // 4.4: a pending retry-rule escalation overrides the
        // EXECUTE model for this turn's call.
        let model_override = if phase == Phase::Execute {
            state
                .execute_state
                .pending_model_escalation
                .and_then(|t| state.tier_model(t).map(str::to_string))
        } else {
            None
        };

        // Steps 5-7: execute the turn and check transitions.
        let turn_failed = match phase {
            Phase::Plan => {
                plan_turn::run_plan_turn(
                    state,
                    conn,
                    client,
                    &assembled,
                    plan_dfpep.as_deref(),
                    budget,
                    turn_number,
                    params,
                )
                .await
            }
            Phase::Orient => {
                orient::run_orient_turn(
                    state,
                    conn,
                    client,
                    dispatcher,
                    tool_ctx,
                    &mut assembled,
                    scan_start,
                    history,
                    phase,
                    turn_number,
                    params,
                    &mut plan_dfpep,
                )
                .await
            }
            Phase::Execute => {
                let failed = execute::run_execute_turn(
                    state,
                    conn,
                    client,
                    dispatcher,
                    tool_ctx,
                    &mut assembled,
                    scan_start,
                    history,
                    turn_number,
                    &pin,
                    budget,
                    params,
                    model_override,
                )
                .await;
                // 4.4: consume one cooldown turn; at zero the
                // pending escalation clears and normal Tier-2
                // routing resumes.
                if state.execute_state.pending_model_escalation.is_some() {
                    let exec = &mut state.execute_state;
                    exec.escalation_cooldown_turns_remaining =
                        exec.escalation_cooldown_turns_remaining.saturating_sub(1);
                    if exec.escalation_cooldown_turns_remaining == 0 {
                        exec.pending_model_escalation = None;
                    }
                }
                failed
            }
            Phase::Verify => {
                match verify::run_verify_turn(
                    state,
                    conn,
                    client,
                    dispatcher,
                    tool_ctx,
                    &mut assembled,
                    scan_start,
                    history,
                    turn_number,
                    &pin,
                    budget,
                    params,
                )
                .await
                {
                    verify::VerifyOutcome::Accepted => {
                        if finalize_current_phase(state, TransitionReason::NaturalCompletion, conn)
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
                    }
                    verify::VerifyOutcome::Rejected {
                        re_entry_planned: true,
                        failing,
                    } => {
                        state.verify_state.cycles = state.verify_state.cycles.saturating_add(1);
                        state.execute_state.last_task_complete_rejection = Some(failing.clone());
                        if let Some(exec_history) = histories.get_mut(&Phase::Execute) {
                            exec_history.push(ChatMessage::user(format!(
                                "VERIFY rejected task_complete: {}. Fix the failing \
                                 criteria, keep working on the current node, and \
                                 complete it.",
                                failing.join(", ")
                            )));
                        }
                        execute_transition(
                            state,
                            Phase::Execute,
                            TransitionReason::ValidationFailure,
                            conn,
                        )
                        .is_err()
                    }
                    verify::VerifyOutcome::Rejected { .. } | verify::VerifyOutcome::Continue => {
                        false
                    }
                    verify::VerifyOutcome::Failed => true,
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

        // Sub-phase 3.9: post-turn TDG progress (the completion
        // detector ran inside the EXECUTE turn above).
        if phase == Phase::Execute {
            send_tdg_progress(state);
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

/// Sub-phase 3.9: publish TDG completed/current/remaining node
/// names for the live TUI task panel. No-op without a plan.
fn send_tdg_progress(state: &PhaseStateMachine) {
    let Some(plan) = &state.plan_state.task_plan_full else {
        return;
    };
    let exec = &state.execute_state;
    let name_of = |id: &NodeId| -> String {
        plan.nodes
            .iter()
            .find(|node| node.node_id == *id)
            .map_or_else(|| id.0.to_string(), |node| node.entity_name.clone())
    };
    let completed_names: Vec<String> = plan
        .topological_order
        .iter()
        .filter(|id| exec.completed_node_ids.contains(*id))
        .map(&name_of)
        .collect();
    let (current, remaining_names) = match plan.topological_order.get(exec.current_node_index) {
        Some(id) if !exec.completed_node_ids.contains(id) => {
            let remaining = plan.topological_order[exec.current_node_index + 1..]
                .iter()
                .filter(|next| !exec.completed_node_ids.contains(*next))
                .map(&name_of)
                .collect();
            (Some(name_of(id)), remaining)
        }
        _ => (None, Vec::new()),
    };
    state.tracer.send_state(StateUpdate::TdgProgress {
        completed_names,
        current,
        remaining_names,
    });
}
