//! The layered context assembler (sub-phase 3.2).
//!
//! Every request's message array is ordered:
//! Layer 0 Base System, Layer 1 PinnedBuffer, Layer 2 phase system
//! prompt (concatenated into ONE System message — Ollama merges
//! multiple system messages anyway, so the assembler owns the
//! ordering), Layer 3 tool schema (request-level, never a message),
//! Layer 4 session memory (empty until GAPMS, Phase 7), Layer 5
//! task context (first User message), Layer 6 within-phase history.
//!
//! The assembler is a pure function of session state. The trim
//! protocol drops oldest history pairs to fit the phase budget;
//! the System message (Base + PinnedBuffer + phase prompt) is
//! never trimmed.

use agent_core::prompts::{
    phase_system_prompt, BASE_SYSTEM, EXECUTE_TASK_CONTEXT_TEMPLATE, ORIENT_TASK_CONTEXT_TEMPLATE,
    PINNED_BUFFER_TEMPLATE, PLAN_TASK_CONTEXT_TEMPLATE, VERIFY_TASK_CONTEXT_TEMPLATE,
};
use agent_core::types::{BudgetState, Phase};

use crate::ollama::llm::{ChatMessage, ModelRequest};

use super::orient::{accumulated_section, compute_hints};
use super::state::PhaseStateMachine;
use super::transitions::phase_str;

/// Budget snapshot filled into the PinnedBuffer each turn.
pub struct BudgetPin {
    /// Derived budget state (Nominal/Warning/Critical/Exhausted).
    pub state: BudgetState,
    /// Percentage of the token budget used, 0-100.
    pub pct_used: u8,
}

/// Abbreviate a qualified entity name to its last two segments
/// (`crate::auth::token::validate` → `token::validate`) for the
/// PinnedBuffer's 100-token allocation.
fn abbreviate_entity(qualified: &str) -> String {
    let parts: Vec<&str> = qualified.split("::").collect();
    if parts.len() <= 2 {
        qualified.to_string()
    } else {
        parts[parts.len() - 2..].join("::")
    }
}

/// Fill the PinnedBuffer template from current session state.
/// `authorized_entities` is empty until the Phase 5 RBAA sets scope
/// (rendered as `PENDING`).
pub fn build_pinned_buffer(
    state: &PhaseStateMachine,
    budget: &BudgetPin,
    authorized_entities: &[String],
) -> String {
    let anchor: String = state.task_description().chars().take(80).collect();
    let entities = if authorized_entities.is_empty() {
        "PENDING".to_string()
    } else {
        authorized_entities
            .iter()
            .map(|name| abbreviate_entity(name))
            .collect::<Vec<_>>()
            .join(", ")
    };
    PINNED_BUFFER_TEMPLATE
        .replace("{task_description_first_80_chars}", &anchor)
        .replace("{authorized_entity_list_or_PENDING}", &entities)
        .replace("{current_phase}", phase_str(state.current_phase))
        .replace("{budget_state}", &format!("{:?}", budget.state))
        .replace("{budget_fraction_pct}", &budget.pct_used.to_string())
}

/// Layer 5 task context for `phase`, templates filled from state.
pub fn build_task_context(
    state: &PhaseStateMachine,
    phase: Phase,
    dfpep_json: Option<&str>,
) -> String {
    match phase {
        Phase::Orient => {
            let turn_number = state.turn_counters.turns_for(Phase::Orient);
            let hints = compute_hints(
                &state.orient_state,
                turn_number,
                state.phase_limits.orient_max,
            );
            ORIENT_TASK_CONTEXT_TEMPLATE
                .replace("{TASK_DESCRIPTION}", state.task_description())
                .replace(
                    "{ACCUMULATED_ENTITIES_SECTION}",
                    &accumulated_section(&state.orient_state),
                )
                .replace(
                    "{TURN_GUIDANCE}",
                    hints.search_guidance.as_deref().unwrap_or_default(),
                )
        }
        Phase::Plan => {
            let task_plan_json = state
                .orient_state
                .task_plan
                .as_ref()
                .and_then(|plan| serde_json::to_string(plan).ok())
                .unwrap_or_else(|| "{}".to_string());
            let dfpep = dfpep_json.unwrap_or("(dependency analysis unavailable)");
            PLAN_TASK_CONTEXT_TEMPLATE
                .replace("{TASK_PLAN_JSON}", &task_plan_json)
                .replace("{DFPEP_RESULT_JSON}", dfpep)
        }
        Phase::Execute => execute_task_context(state),
        Phase::Verify => verify_task_context(state),
    }
}

/// Two-line orientation header for EXECUTE's first turn: what the
/// previous phases produced, without their working history.
fn transition_header(state: &PhaseStateMachine) -> String {
    let turns_of = |phase: Phase| {
        state
            .phase_history
            .iter()
            .find(|record| record.phase == phase)
            .map_or(0, |record| record.turns_used)
    };
    let entities = state
        .orient_state
        .task_plan
        .as_ref()
        .map_or(0, |plan| plan.target_entities.len());
    let nodes = state.plan_state.task_plan_full.as_ref().map_or_else(
        || {
            state
                .plan_state
                .validated_edit_plan
                .as_ref()
                .map_or(0, |plan| plan.nodes.len())
        },
        |full| full.nodes.len(),
    );
    format!(
        "ORIENT complete ({} turns): identified {entities} entities.\n\
         PLAN complete ({} turns): ValidatedEditPlan ready, {nodes} nodes.\n\n",
        turns_of(Phase::Orient),
        turns_of(Phase::Plan),
    )
}

fn execute_task_context(state: &PhaseStateMachine) -> String {
    let (summary, order_list, current_desc, current_file, current_change, current_tests) = match (
        &state.plan_state.task_plan_full,
        &state.plan_state.validated_edit_plan,
    ) {
        (Some(full), _) => {
            let mut summary = String::new();
            for node_id in &full.topological_order {
                if let Some(node) = full.nodes.iter().find(|n| n.node_id == *node_id) {
                    summary.push_str(&format!(
                        "{}: {} ({:?}) — {}\n",
                        node.node_id.0,
                        node.qualified_name,
                        node.change_type,
                        node.change_description
                    ));
                }
            }
            let order_list = full
                .parallel_groups
                .iter()
                .map(|group| {
                    if group.len() == 1 {
                        group
                            .first()
                            .map_or_else(String::new, |id| id.0.to_string())
                    } else {
                        format!(
                            "[{}]",
                            group
                                .iter()
                                .map(|id| id.0.to_string())
                                .collect::<Vec<_>>()
                                .join(", ")
                        )
                    }
                })
                .collect::<Vec<_>>()
                .join(" → ");
            let current = full
                .topological_order
                .get(state.execute_state.current_node_index)
                .and_then(|id| full.nodes.iter().find(|n| n.node_id == *id));
            let (desc, file, change, tests) = match current {
                Some(node) => (
                    node.qualified_name.clone(),
                    node.file_path.display().to_string(),
                    node.change_description.clone(),
                    if node.covering_tests.is_empty() {
                        "(none listed)".to_string()
                    } else {
                        node.covering_tests.join(", ")
                    },
                ),
                None => (
                    "(none)".to_string(),
                    "-".to_string(),
                    "-".to_string(),
                    "(none listed)".to_string(),
                ),
            };
            (summary, order_list, desc, file, change, tests)
        }
        (None, Some(plan)) => {
            let mut summary = String::new();
            for node_id in &plan.topological_order {
                if let Some(node) = plan.nodes.iter().find(|n| n.node_id == *node_id) {
                    summary.push_str(&format!(
                        "- {} — {}\n",
                        node.qualified_name, node.change_description
                    ));
                }
            }
            let order_list = plan
                .topological_order
                .iter()
                .map(u32::to_string)
                .collect::<Vec<_>>()
                .join(", ");
            let current = plan
                .topological_order
                .get(state.execute_state.current_node_index)
                .and_then(|id| plan.nodes.iter().find(|n| n.node_id == *id));
            let (desc, file, change, tests) = match current {
                Some(node) => (
                    node.qualified_name.clone(),
                    node.file_path.clone(),
                    node.change_description.clone(),
                    if node.covering_tests.is_empty() {
                        "(none listed)".to_string()
                    } else {
                        node.covering_tests.join(", ")
                    },
                ),
                None => (
                    "(none)".to_string(),
                    "-".to_string(),
                    "-".to_string(),
                    "(none listed)".to_string(),
                ),
            };
            (summary, order_list, desc, file, change, tests)
        }
        (None, None) => (
            "(no ValidatedEditPlan stored)".to_string(),
            "(empty)".to_string(),
            "(none)".to_string(),
            "-".to_string(),
            "-".to_string(),
            "(none listed)".to_string(),
        ),
    };
    let body = EXECUTE_TASK_CONTEXT_TEMPLATE
        .replace("{VALIDATED_EDIT_PLAN_SUMMARY}", &summary)
        .replace("{NODE_ORDER_LIST}", &order_list)
        .replace("{CURRENT_NODE_DESCRIPTION}", &current_desc)
        .replace("{CURRENT_NODE_FILE}", &current_file)
        .replace("{CURRENT_NODE_CHANGE_DESC}", &current_change)
        .replace("{CURRENT_NODE_TESTS}", &current_tests);
    // The loop increments turn counters before assembling, so the
    // first EXECUTE turn reads as turn 1.
    let mut out = if state.turn_counters.turns_for(Phase::Execute) <= 1 {
        format!("{}{body}", transition_header(state))
    } else {
        body
    };
    // Sub-phase 3.5: PLAN-A constraints ride along as a pinned
    // section (CSL CompactionInvariant registration lands Phase 7).
    if let Some(document) = &state.plan_state.constraint_document {
        if !document.constraints.is_empty() {
            out.push_str(&format!(
                "\nConstraints ({}):\n{}\n",
                document.constraint_count,
                super::plan::constraint_summary(document)
            ));
        }
    }
    out
}

fn verify_task_context(state: &PhaseStateMachine) -> String {
    let total = state
        .plan_state
        .validated_edit_plan
        .as_ref()
        .map_or(0, |plan| plan.topological_order.len());
    let files = if state.verify_state.edited_files.is_empty() {
        "(none recorded)".to_string()
    } else {
        state.verify_state.edited_files.join("\n")
    };
    VERIFY_TASK_CONTEXT_TEMPLATE
        .replace(
            "{NODES_COMPLETED}",
            &state.execute_state.completed_nodes.to_string(),
        )
        .replace("{NODES_TOTAL}", &total.to_string())
        .replace("{CHANGED_FILES_LIST}", &files)
}

/// Conservative token estimate: character count / 3.
fn estimate_chars(chars: usize) -> u32 {
    u32::try_from(chars / 3).unwrap_or(u32::MAX)
}

fn estimate_messages(system: &str, task_ctx: &str, history: &[ChatMessage]) -> u32 {
    let chars = system.chars().count()
        + task_ctx.chars().count()
        + history
            .iter()
            .map(|m| m.content.chars().count())
            .sum::<usize>();
    estimate_chars(chars)
}

/// Assemble the ordered message array for the next request:
/// `[System, task context, ...history]` plus the estimated token
/// count. Applies the trim protocol when the estimate exceeds the
/// phase budget (context window minus tool-schema overhead):
/// oldest history pairs are dropped first; the task context is
/// truncated only as a last resort. The System message is never
/// trimmed. Returns the (possibly trimmed) history inside the
/// message array — callers store the tail back as turn history.
pub fn assemble(
    state: &PhaseStateMachine,
    history: &[ChatMessage],
    budget: &BudgetPin,
    dfpep_json: Option<&str>,
    project_memory: Option<&str>,
) -> (Vec<ChatMessage>, u32) {
    let phase = state.current_phase;
    let mut system = String::from(BASE_SYSTEM);
    system.push_str("\n\n");
    system.push_str(&build_pinned_buffer(state, budget, &[]));
    system.push_str("\n\n");
    system.push_str(phase_system_prompt(phase));
    if let Some(memory) = project_memory {
        if !memory.is_empty() {
            system.push_str("\n\n");
            system.push_str(memory);
        }
    }
    let mut task_ctx = build_task_context(state, phase, dfpep_json);
    let mut hist: Vec<ChatMessage> = history.to_vec();
    let mut estimate = estimate_messages(&system, &task_ctx, &hist);

    let window = state.context_tokens_for_phase(phase);
    if window > 0 {
        let overhead = estimate_chars(state.tool_schema_json(phase).chars().count());
        let limit = window.saturating_sub(overhead);
        let mut dropped = 0usize;
        while estimate > limit && hist.len() >= 2 {
            hist.drain(0..2);
            dropped += 2;
            estimate = estimate_messages(&system, &task_ctx, &hist);
        }
        if estimate > limit {
            let system_est = estimate_chars(system.chars().count());
            let task_budget_chars =
                usize::try_from(limit.saturating_sub(system_est)).unwrap_or(usize::MAX) * 3;
            if task_ctx.chars().count() > task_budget_chars {
                task_ctx = task_ctx.chars().take(task_budget_chars).collect();
                estimate = estimate_messages(&system, &task_ctx, &hist);
            }
        }
        if dropped > 0 || estimate > limit {
            log::warn!(
                "prompt context trimmed for {phase:?}: dropped {dropped} oldest \
                 history messages, estimate {estimate} against limit {limit}"
            );
        }
    }

    let mut messages = vec![ChatMessage::system(system), ChatMessage::user(task_ctx)];
    messages.extend(hist);
    (messages, estimate)
}

/// PLAN-phase `ModelRequest`: no tools, PLAN temperature/context.
pub fn build_plan_request(state: &PhaseStateMachine, messages: Vec<ChatMessage>) -> ModelRequest {
    let mut request = ModelRequest::new(Phase::Plan, messages);
    request.tools = Vec::new();
    request.temperature = Some(state.temperature_for_phase(Phase::Plan));
    request.context_window = Some(state.context_tokens_for_phase(Phase::Plan));
    request
}
