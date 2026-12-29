//! EXECUTE phase executor (sub-phase 3.6): drives one turn of TDG
//! node work per call — context hints are built by `context.rs`,
//! tool results are accumulated into `ExecutePhaseState`, the
//! completion detector advances nodes objectively (edit applied +
//! covering tests pass), checkpoints persist to `task_plans`, and
//! completion transitions to VERIFY. Extracted from `loop.rs`
//! (3.4/3.5 precedent); the loop keeps Step-2 limit handling and
//! the Step-8 budget hooks.

use std::sync::{Arc, Mutex};

use rusqlite::Connection;

use agent_core::trace::TraceEvent;
use agent_core::types::{BudgetTracker, NodeId, Phase, TDGNode, TaskPlanFull};
use tools::ToolContext;

use crate::ollama::llm::{ChatMessage, LLMClient};
use crate::toolcall::{run_turn, Dispatcher};

use super::context::BudgetPin;
use super::detect::{attribute, criterion_names, current_group, node_satisfied, path_matches};
use super::runners::{scan_execute_messages, scan_new_messages};
use super::state::{PhaseStateMachine, TransitionReason};
use super::transitions::{execute_transition, tracker_tokens};
use super::SessionLoopParams;

fn find_node(plan: &TaskPlanFull, id: NodeId) -> Option<&TDGNode> {
    plan.nodes.iter().find(|n| n.node_id == id)
}

fn write_checkpoint(state: &mut PhaseStateMachine, conn: &Connection, plan: &TaskPlanFull) {
    state.execute_state.checkpoint_count += 1;
    let number = state.execute_state.checkpoint_count;
    let completed: Vec<String> = state
        .execute_state
        .completed_node_ids
        .iter()
        .filter_map(|id| find_node(plan, *id).map(|n| n.qualified_name.clone()))
        .collect();
    let current_name = plan
        .topological_order
        .get(state.execute_state.current_node_index)
        .and_then(|id| find_node(plan, *id))
        .map_or_else(|| "(none)".to_string(), |n| n.qualified_name.clone());
    let halted = state.execute_state.all_nodes_complete;
    let payload = serde_json::json!({
        "checkpoint_number": number,
        "current_node_index": state.execute_state.current_node_index,
        "completed_node_ids": state.execute_state.completed_node_ids
            .iter().map(|id| id.0).collect::<Vec<_>>(),
        "topological_order": plan.topological_order
            .iter().map(|id| id.0).collect::<Vec<_>>(),
        "session_commits": state.execute_state.session_commits,
        "session_edited_files": state.execute_state.session_edited_files,
        "all_nodes_complete": halted,
    });
    let _ = conn.execute(
        "UPDATE task_plans SET checkpoint = ?1, checkpoint_count = ?2 \
         WHERE rowid = (SELECT MAX(rowid) FROM task_plans WHERE session_id = ?3)",
        rusqlite::params![
            payload.to_string(),
            i64::from(number),
            state.session_id.to_string()
        ],
    );
    let _ = state.tracer.record(TraceEvent::Checkpoint {
        checkpoint_number: number,
        description: format!("nodes {} complete, current {current_name}", completed.len()),
        completed_nodes: completed,
        last_commit: state.execute_state.session_commits.last().cloned(),
    });
}

fn finish_execute(
    state: &mut PhaseStateMachine,
    conn: &Connection,
    budget: &Arc<Mutex<BudgetTracker>>,
    reason: &str,
) -> bool {
    let plan = state.plan_state.task_plan_full.clone();
    let (nodes_total, edited_files) = match &plan {
        Some(p) => (
            u32::try_from(p.nodes.len()).unwrap_or(u32::MAX),
            state.execute_state.session_edited_files.clone(),
        ),
        None => (0, state.verify_state.edited_files.clone()),
    };
    let _ = state.tracer.record(TraceEvent::ExecuteComplete {
        transition_reason: reason.to_string(),
        nodes_completed: u32::try_from(state.execute_state.completed_count()).unwrap_or(u32::MAX),
        nodes_total,
        edited_files,
        commits: state.execute_state.session_commits.clone(),
        total_turns: state.turn_counters.turns_for(Phase::Execute),
        total_tokens: tracker_tokens(budget),
    });
    execute_transition(
        state,
        Phase::Verify,
        TransitionReason::NaturalCompletion,
        conn,
    )
    .is_err()
}

/// Run one EXECUTE turn. Returns true when the turn failed.
#[allow(clippy::too_many_arguments)]
pub async fn run_execute_turn(
    state: &mut PhaseStateMachine,
    conn: &Connection,
    client: &Arc<LLMClient>,
    dispatcher: &Dispatcher,
    tool_ctx: &ToolContext,
    assembled: &mut Vec<ChatMessage>,
    scan_start: usize,
    history: &mut Vec<ChatMessage>,
    turn_number: u32,
    pin: &BudgetPin,
    budget: &Arc<Mutex<BudgetTracker>>,
    params: &SessionLoopParams,
) -> bool {
    let plan = state.plan_state.task_plan_full.clone();
    let current_id = plan.as_ref().and_then(|p| {
        p.topological_order
            .get(state.execute_state.current_node_index)
            .copied()
    });
    if let (Some(plan_ref), Some(cid)) = (plan.as_ref(), current_id) {
        if let Some(node) = find_node(plan_ref, cid) {
            let _ = state.tracer.record(TraceEvent::ExecuteTurnStarted {
                turn_number: u8::try_from(turn_number).unwrap_or(u8::MAX),
                node_index: u32::try_from(state.execute_state.current_node_index)
                    .unwrap_or(u32::MAX),
                node_qualified_name: node.qualified_name.clone(),
                completed_nodes_count: u32::try_from(state.execute_state.completed_count())
                    .unwrap_or(u32::MAX),
                nodes_total: u32::try_from(plan_ref.nodes.len()).unwrap_or(u32::MAX),
                budget_state: pin.state,
            });
        }
        let attempts = state.execute_state.node_attempts.entry(cid).or_insert(0);
        *attempts = attempts.saturating_add(1);
    }
    let outcome = match run_turn(
        client,
        dispatcher,
        tool_ctx,
        assembled,
        Phase::Execute,
        turn_number,
        params.max_rounds,
        params.max_content_chars,
    )
    .await
    {
        Ok(outcome) => outcome,
        Err(_error) => return true,
    };
    *history = assembled[2..].to_vec();
    let new_messages: Vec<ChatMessage> = history[scan_start..].to_vec();
    // VERIFY-facing bookkeeping (3.1 compat).
    let vscan = scan_new_messages(&new_messages);
    for file in &vscan.edited_files {
        if !state.verify_state.edited_files.contains(file) {
            state.verify_state.edited_files.push(file.clone());
        }
    }
    if vscan.tests_passed {
        state.verify_state.tests_passed = true;
    }
    if outcome.task_complete {
        state.execute_state.task_complete_accepted = true;
        state.execute_state.last_task_complete_rejection = None;
    }
    let Some(plan) = plan else {
        // No TDG: pre-3.6 passthrough behavior.
        if outcome.task_complete {
            return finish_execute(state, conn, budget, "TaskCompleteAccepted");
        }
        return false;
    };
    let scan = scan_execute_messages(&new_messages);
    for edit in &scan.edits {
        if edit.success {
            if !state
                .execute_state
                .session_edited_files
                .contains(&edit.path)
            {
                state
                    .execute_state
                    .session_edited_files
                    .push(edit.path.clone());
            }
            for node in &plan.nodes {
                if path_matches(&edit.path, &node.file_path.to_string_lossy()) {
                    state.execute_state.test_after_edit.remove(&node.node_id);
                }
            }
            state.execute_state.last_edit_failure = None;
        } else {
            let detail = if edit.message.is_empty() {
                "edit failed".to_string()
            } else {
                edit.message.clone()
            };
            state.execute_state.last_edit_failure = Some(format!("{}: {detail}", edit.path));
        }
    }
    for mut result in scan.test_results {
        result.captured_turn = turn_number;
        if let Some(id) = attribute(&result.targets, &plan, current_id) {
            state.execute_state.test_after_edit.insert(id);
            state.execute_state.last_test_results.insert(id, result);
        }
    }
    state.execute_state.session_commits.extend(scan.commits);
    if !outcome.task_complete {
        if let Some(rejection) = scan.task_complete_rejection {
            state.execute_state.last_task_complete_rejection = Some(rejection);
        }
    }
    // Completion detection (objective; infrastructure decides).
    let mut fired = false;
    if let Some(cid) = current_id {
        if !state.execute_state.all_nodes_complete {
            let group = current_group(&plan, cid);
            let satisfied = group.iter().all(|id| {
                find_node(&plan, *id).is_some_and(|n| node_satisfied(n, &state.execute_state))
            });
            if satisfied {
                fired = true;
                for id in &group {
                    if state.execute_state.completed_node_ids.insert(*id) {
                        if let Some(node) = find_node(&plan, *id) {
                            let tests_passed = state
                                .execute_state
                                .last_test_results
                                .get(id)
                                .map_or(0, |r| r.pass_count);
                            let _ = state.tracer.record(TraceEvent::NodeCompletionDetected {
                                node_id: *id,
                                node_qualified_name: node.qualified_name.clone(),
                                detection_criterion: criterion_names(node),
                                turn_number: u8::try_from(turn_number).unwrap_or(u8::MAX),
                                tests_passed,
                                completed_nodes_count: u32::try_from(
                                    state.execute_state.completed_count(),
                                )
                                .unwrap_or(u32::MAX),
                                nodes_total: u32::try_from(plan.nodes.len()).unwrap_or(u32::MAX),
                            });
                        }
                    }
                }
                while plan
                    .topological_order
                    .get(state.execute_state.current_node_index)
                    .is_some_and(|id| state.execute_state.completed_node_ids.contains(id))
                {
                    state.execute_state.current_node_index += 1;
                }
                if let Some(next) = plan
                    .topological_order
                    .get(state.execute_state.current_node_index)
                    .copied()
                {
                    let _ = state.tracer.record(TraceEvent::NodeAdvanced {
                        from_node_id: cid,
                        to_node_id: next,
                        remaining_nodes: u32::try_from(
                            plan.topological_order.len()
                                - state.execute_state.current_node_index
                                - 1,
                        )
                        .unwrap_or(u32::MAX),
                    });
                } else {
                    state.execute_state.all_nodes_complete = true;
                }
            }
        }
    }
    if !fired {
        if let Some(cid) = current_id {
            if state.execute_state.node_attempts.get(&cid).copied() == Some(3) {
                let name = find_node(&plan, cid)
                    .map_or_else(|| "?".to_string(), |n| n.qualified_name.clone());
                log::warn!(
                    "EXECUTE node {name} consuming 3+ turns without progress; \
                     consider a different approach"
                );
            }
        }
    }
    if outcome.task_complete || state.execute_state.all_nodes_complete {
        let reason = if outcome.task_complete {
            "TaskCompleteAccepted"
        } else {
            "AllNodesComplete"
        };
        return finish_execute(state, conn, budget, reason);
    }
    let interval = u32::from(params.checkpoint_interval_turns);
    let execute_turns = u32::from(state.turn_counters.turns_for(Phase::Execute));
    if interval > 0 && execute_turns > 0 && execute_turns % interval == 0 {
        write_checkpoint(state, conn, &plan);
    }
    false
}
