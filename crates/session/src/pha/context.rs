//! Phase context builder (MVP): assembles the initial message
//! array for a phase and the `ModelRequest` for PLAN calls.
//!
//! MVP layering only: Layer 0 (base const) + Layer 2 (minimal phase
//! prompts) + Layer 3 (phase-scoped tools). PinnedConstraints,
//! Session Memory, and Task Context layers arrive in sub-phase 3.2.
//! Non-PLAN turns run through `toolcall::run_turn`, which builds its
//! own request from the history assembled here (tools per phase,
//! client-resolved context window).

use crate::ollama::llm::{ChatMessage, ModelRequest};
use crate::toolcall::schemas::tool_definitions_for;
use agent_core::types::Phase;

use super::state::PhaseStateMachine;

/// Layer 0 — base system prompt (all phases).
pub const BASE_SYSTEM_PROMPT: &str = "You are a coding agent working in the user's repository. \
Use the available tools to read real code before changing it. \
Follow the current phase's instructions exactly.";

/// Layer 2 — ORIENT (read-only analysis).
pub const ORIENT_SYSTEM_PROMPT: &str =
    "Phase: ORIENT — read-only analysis. No edits in this phase.\n\n\
Your job: understand the task, locate the relevant code, identify dependencies.\n\n\
Steps (in order):\n\
1. Use search_code to find the entities mentioned in the task.\n\
2. Use get_callers and get_dependencies to understand impact scope.\n\
3. Use get_schema if any database entities are involved.\n\
4. Output a TaskPlan with: target_entities[], dependency_entities[], \
test_coverage[], risk_flags[], estimated_complexity.\n\n\
Do not propose solutions. Do not edit. Do not guess file contents — read them.";

/// Layer 2 — PLAN (structured output only, no tools).
pub const PLAN_SYSTEM_PROMPT: &str = "Phase: PLAN — produce the edit plan.\n\n\
Based on the TaskPlan and dependency analysis provided, produce a \
ValidatedEditPlan JSON object matching the required schema: nodes (one per \
entity that must change, with qualified_name, file_path, change_type, a \
one-sentence change_description, and covering_tests), edges, \
parallel_groups, topological_order, complexity (Simple/Moderate/Complex), \
and token_budget matching the complexity (15000/35000/75000). \
Use the actual qualified names from the TaskPlan. No tools are available.";

/// Layer 2 — EXECUTE (edit following the plan).
pub const EXECUTE_SYSTEM_PROMPT: &str = "Phase: EXECUTE — carry out the ValidatedEditPlan.\n\n\
Work through the nodes in topological order. For each node: read the file, \
make exactly the planned change, then run the node's covering tests. \
Stay within the plan — do not re-plan. When every node is done and tests \
pass, call task_complete with a summary of the work.";

/// Layer 2 — VERIFY (confirmation only).
pub const VERIFY_SYSTEM_PROMPT: &str = "Phase: VERIFY — confirm the work.\n\n\
Run the full test suite, inspect the diff, and spot-check the changed \
files. Do not make new edits. When verification passes, call \
task_complete with a summary.";

/// Combined system prompt for `phase` (Layer 0 + Layer 2).
pub fn system_prompt_for(phase: Phase) -> String {
    let phase_prompt = match phase {
        Phase::Orient => ORIENT_SYSTEM_PROMPT,
        Phase::Plan => PLAN_SYSTEM_PROMPT,
        Phase::Execute => EXECUTE_SYSTEM_PROMPT,
        Phase::Verify => VERIFY_SYSTEM_PROMPT,
    };
    format!("{BASE_SYSTEM_PROMPT}\n\n{phase_prompt}")
}

/// Initial message array for `phase`: system prompt + phase seed
/// message(s). Within-phase history is appended by the loop.
pub fn initial_messages(
    state: &PhaseStateMachine,
    phase: Phase,
    dfpep_json: Option<&str>,
) -> Vec<ChatMessage> {
    let mut messages = vec![ChatMessage::system(system_prompt_for(phase))];
    match phase {
        Phase::Orient => {
            messages.push(ChatMessage::user(format!(
                "Task: {}\n\nUse the available tools to understand what needs \
                 to change. When you have identified the relevant entities, \
                 produce a TaskPlan as a JSON code block.",
                state.task_description()
            )));
        }
        Phase::Plan => {
            let task_plan_json = state
                .orient_state
                .task_plan
                .as_ref()
                .and_then(|plan| serde_json::to_string(plan).ok())
                .unwrap_or_else(|| "{}".to_string());
            messages.push(ChatMessage::user(format!(
                "TaskPlan from ORIENT:\n```json\n{task_plan_json}\n```"
            )));
            let dfpep = dfpep_json.unwrap_or("(dependency analysis unavailable)");
            messages.push(ChatMessage::user(format!(
                "Dependency analysis (DFPEP):\n{dfpep}"
            )));
            messages.push(ChatMessage::user(
                "Based on the TaskPlan and dependency analysis above, produce \
                 a ValidatedEditPlan. The plan must include:\n\
                 - nodes: one entry per entity that needs to change\n\
                 - edges: dependency ordering between nodes\n\
                 - topological_order: execution sequence\n\
                 - complexity: Simple/Moderate/Complex based on node count \
                 and community span\n\
                 - token_budget: 15000/35000/75000 matching complexity\n\n\
                 For each node: provide a specific change_description in one \
                 sentence explaining what changes and why. Use the actual \
                 qualified names from the TaskPlan."
                    .to_string(),
            ));
        }
        Phase::Execute => {
            messages.push(ChatMessage::user(execute_seed(state)));
        }
        Phase::Verify => {
            let edited = if state.verify_state.edited_files.is_empty() {
                "(none recorded)".to_string()
            } else {
                state.verify_state.edited_files.join(", ")
            };
            messages.push(ChatMessage::user(format!(
                "Verification phase. Files edited this session: {edited}\n\n\
                 Run the full test suite with run_tests, inspect the diff \
                 with git_diff, then call task_complete with a summary if \
                 everything passes."
            )));
        }
    }
    messages
}

fn execute_seed(state: &PhaseStateMachine) -> String {
    let Some(plan) = &state.plan_state.validated_edit_plan else {
        return "ValidatedEditPlan ready. Begin execution following the plan \
                in the system context."
            .to_string();
    };
    let mut order = String::new();
    for node_id in &plan.topological_order {
        if let Some(node) = plan.nodes.iter().find(|n| n.node_id == *node_id) {
            order.push_str(&format!(
                "- {} — {}\n",
                node.qualified_name, node.change_description
            ));
        }
    }
    let first = plan
        .topological_order
        .first()
        .and_then(|id| plan.nodes.iter().find(|n| n.node_id == *id));
    let current = match first {
        Some(node) => format!(
            "Current node: {}\n  File: {}\n  Change: {}\n  Tests: {}",
            node.qualified_name,
            node.file_path,
            node.change_description,
            if node.covering_tests.is_empty() {
                "(none listed)".to_string()
            } else {
                node.covering_tests.join(", ")
            }
        ),
        None => "Current node: (none)".to_string(),
    };
    format!(
        "ValidatedEditPlan ready. Begin execution.\n\nEdit order:\n{order}\n{current}\n\n\
         Execute the plan in topological order. After editing each entity: \
         run its covering tests. When all nodes complete and tests pass: \
         call task_complete."
    )
}

/// PLAN-phase `ModelRequest`: no tools, PLAN temperature/context.
pub fn build_plan_request(state: &PhaseStateMachine, messages: Vec<ChatMessage>) -> ModelRequest {
    let mut request = ModelRequest::new(Phase::Plan, messages);
    request.tools = Vec::new();
    request.temperature = Some(state.temperature_for_phase(Phase::Plan));
    request.context_window = Some(state.context_tokens_for_phase(Phase::Plan));
    request
}

/// Generic `ModelRequest` for `phase` over an assembled history
/// (used by tests and future runners; the MVP loop's non-PLAN turns
/// go through `toolcall::run_turn`, which attaches phase tools).
pub fn build_model_request(
    state: &PhaseStateMachine,
    phase: Phase,
    messages: Vec<ChatMessage>,
) -> ModelRequest {
    let mut request = ModelRequest::new(phase, messages);
    if phase != Phase::Plan {
        request.tools = tool_definitions_for(phase);
    }
    request.temperature = Some(state.temperature_for_phase(phase));
    request.context_window = Some(state.context_tokens_for_phase(phase));
    request
}
