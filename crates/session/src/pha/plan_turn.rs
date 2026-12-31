//! PLAN turn dispatch for the main loop (sub-phase 3.5): one step per
//! turn, keyed on `TaskPlan.estimated_complexity` — Simple runs the
//! combined protocol in a single turn, Moderate runs A+B then C,
//! Complex runs A, B, C across three turns. Extracted from `loop.rs`
//! to keep both files within the 400-line limit; semantics mirror the
//! original inline branch exactly.

use std::sync::{Arc, Mutex};

use rusqlite::Connection;

use agent_core::trace::TraceEvent;
use agent_core::types::{BudgetState, BudgetTracker, Phase, TaskComplexity, ValidatedEditPlan};

use crate::ollama::llm::{ChatMessage, LLMClient, ModelRequest};

use super::context::build_plan_request;
use super::extract::fallback_task_plan;
use super::plan;
use super::plan_store::store_plan;
use super::state::{PhaseStateMachine, PlanStep, TransitionReason};
use super::tdg::{build_tdg, minimal_plan};
use super::transitions::{execute_transition, refresh_budget};
use super::SessionLoopParams;

#[allow(clippy::too_many_arguments)]
pub async fn run_plan_turn(
    state: &mut PhaseStateMachine,
    conn: &Connection,
    client: &Arc<LLMClient>,
    assembled: &[ChatMessage],
    plan_dfpep: Option<&str>,
    budget: &Arc<Mutex<BudgetTracker>>,
    turn_number: u32,
    params: &SessionLoopParams,
) -> bool {
    if !state.plan_state.protocol_started {
        state.plan_state.protocol_started = true;
        let task_plan = state.orient_state.task_plan.clone();
        state.plan_state.dfpep_entity_list = match &task_plan {
            Some(tp) => plan::dfpep_entity_list(plan_dfpep, tp),
            None => Vec::new(),
        };
        state.plan_state.plan_step = match task_plan.as_ref().map(|tp| tp.estimated_complexity) {
            Some(TaskComplexity::Moderate) | Some(TaskComplexity::Complex) => PlanStep::A,
            _ => PlanStep::Combined,
        };
    }
    let exhausted = refresh_budget(budget, turn_number) == BudgetState::Exhausted;
    let moderate = matches!(
        state
            .orient_state
            .task_plan
            .as_ref()
            .map(|tp| tp.estimated_complexity),
        Some(TaskComplexity::Moderate)
    );
    let minimal = |state: &PhaseStateMachine| {
        let tp = state
            .orient_state
            .task_plan
            .clone()
            .unwrap_or_else(|| fallback_task_plan(state.session_id, state.task_description()));
        minimal_plan(&tp, &params.budget_config)
    };
    fn request(state: &PhaseStateMachine, assembled: &[ChatMessage]) -> ModelRequest {
        build_plan_request(state, assembled.to_vec())
    }
    let mut ready: Option<ValidatedEditPlan> = None;
    let mut turn_failed = false;
    match state.plan_state.plan_step {
        PlanStep::Combined => {
            match plan::run_plan_combined(
                state,
                client,
                request(state, assembled),
                params.plan_max_corrections,
            )
            .await
            {
                Ok(value) => ready = value,
                Err(_error) => turn_failed = true,
            }
        }
        PlanStep::A => {
            match plan::run_plan_a(
                state,
                client,
                request(state, assembled),
                params.plan_max_corrections,
            )
            .await
            {
                Ok(()) => {
                    if moderate {
                        if exhausted {
                            ready = Some(minimal(state));
                        } else {
                            match plan::run_plan_b(
                                state,
                                client,
                                request(state, assembled),
                                params.plan_max_corrections,
                            )
                            .await
                            {
                                Ok(()) => state.plan_state.plan_step = PlanStep::C,
                                Err(_error) => turn_failed = true,
                            }
                        }
                    } else {
                        state.plan_state.plan_step = PlanStep::B;
                    }
                }
                Err(_error) => turn_failed = true,
            }
        }
        PlanStep::B => {
            if exhausted {
                ready = Some(minimal(state));
            } else {
                match plan::run_plan_b(
                    state,
                    client,
                    request(state, assembled),
                    params.plan_max_corrections,
                )
                .await
                {
                    Ok(()) => state.plan_state.plan_step = PlanStep::C,
                    Err(_error) => turn_failed = true,
                }
            }
        }
        PlanStep::C => {
            if exhausted {
                ready = Some(minimal(state));
            } else {
                match plan::run_plan_c(
                    state,
                    client,
                    request(state, assembled),
                    params.plan_max_corrections,
                )
                .await
                {
                    Ok(value) => ready = value,
                    Err(_error) => turn_failed = true,
                }
            }
        }
        PlanStep::Done => {}
    }
    if let Some(validated) = ready {
        state.plan_state.validated_edit_plan = Some(validated.clone());
        state.plan_state.plan_step = PlanStep::Done;
        let task_plan = state
            .orient_state
            .task_plan
            .clone()
            .unwrap_or_else(|| fallback_task_plan(state.session_id, state.task_description()));
        let quality = if validated.fallback_extraction_used {
            validated.fallback_confidence
        } else {
            1.0
        };
        let full = build_tdg(
            conn,
            &validated,
            task_plan,
            state.plan_state.constraint_document.clone(),
            state.plan_state.validation_result.clone(),
            quality,
            &params.budget_config,
        );
        state.plan_state.task_plan_full = Some(full.clone());
        if store_plan(conn, state, &full).is_err() {
            true
        } else {
            let _ = state.tracer.record(TraceEvent::PlanComplete {
                task_plan_full: Box::new(full.clone()),
                complexity: full.complexity,
                node_count: u32::try_from(full.nodes.len()).unwrap_or(u32::MAX),
                parallel_group_count: u32::try_from(full.parallel_groups.len()).unwrap_or(u32::MAX),
                multi_agent_viable: full.multi_agent_viable,
                total_turns: state.turn_counters.turns_for(Phase::Plan),
                total_tokens: state.plan_state.plan_tokens_total,
                plan_quality_score: full.plan_quality_score,
            });
            execute_transition(
                state,
                Phase::Execute,
                TransitionReason::NaturalCompletion,
                conn,
            )
            .is_err()
        }
    } else {
        turn_failed
    }
}
