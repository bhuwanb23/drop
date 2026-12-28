#![allow(clippy::unwrap_used, clippy::panic, clippy::expect_used)]
//! Guide tests 1-5, 7-11, 13, 14 for prompt injection
//! (sub-phase 3.2): the const prompts, PinnedBuffer ordering and
//! survival, history reset shape, tool catalog, token estimate,
//! trim protocol, template filling, and message-array structure.
//! Loop-level parts (6, 12, 15) live in prompt_loop_tests.rs.

mod common;

use std::path::PathBuf;

use agent_core::config::PhasesConfig;
use agent_core::db;
use agent_core::prompts::{
    phase_system_prompt, BASE_SYSTEM, EXECUTE_SYSTEM, ORIENT_SYSTEM, PLAN_SYSTEM, VERIFY_SYSTEM,
};
use agent_core::trace::create_session_with_tiers;
use agent_core::types::{BudgetState, Phase, SessionId, ValidatedEditPlan};
use common::*;
use serde_json::json;
use session::ollama::llm::{ChatMessage, Role};
use session::pha::context::{assemble, build_pinned_buffer, BudgetPin};
use session::pha::state::{PhaseStateMachine, TransitionReason};
use session::pha::transitions::execute_transition;
use session::toolcall::schemas::{tool_definitions_for, ALL_TOOL_NAMES};

const TASK: &str = "add a hello_world function to src/module0.rs";

fn pin() -> BudgetPin {
    BudgetPin {
        state: BudgetState::Nominal,
        pct_used: 7,
    }
}

fn machine_with(phases: &PhasesConfig) -> PhaseStateMachine {
    PhaseStateMachine::new(
        SessionId::new(),
        TASK.to_string(),
        phases,
        &test_assignment(),
        test_tracer(),
    )
}

fn machine() -> PhaseStateMachine {
    let config = test_config();
    machine_with(&config.phases)
}

fn machine_at(phase: Phase) -> PhaseStateMachine {
    let mut state = machine();
    state.current_phase = phase;
    state
}

fn system_of(messages: &[ChatMessage]) -> &str {
    &messages[0].content
}

fn joined(messages: &[ChatMessage]) -> String {
    messages
        .iter()
        .map(|m| m.content.as_str())
        .collect::<Vec<_>>()
        .join("\n")
}

fn sample_plan() -> ValidatedEditPlan {
    serde_json::from_value(json!({
        "nodes": [{
            "node_id": 0,
            "entity_name": "entity0",
            "qualified_name": "crate::module0::entity0",
            "file_path": "src/module0.rs",
            "change_type": "Fix",
            "change_description": "Fix entity0 to handle the new input contract",
            "covering_tests": ["crate::module0::tests::entity0_ok"],
            "estimated_complexity_score": 2,
            "community_id": 1,
            "is_database_entity": false,
            "is_test_entity": false,
            "must_edit": true,
        }],
        "edges": [],
        "parallel_groups": [[0]],
        "topological_order": [0],
        "complexity": "Simple",
        "token_budget": 15000,
        "multi_agent_viable": false,
        "estimated_turns": 4,
    }))
    .unwrap()
}

/// T1 — Base System present, identical, complete in every phase.
#[test]
fn t1_base_system_every_phase() {
    let rules = [
        "Read the task plan at the start of every response",
        "Do not edit any file not in your authorized scope",
        "re-run the check before accepting the claim",
        "do not edit application code",
        "Completion requires",
    ];
    for phase in [Phase::Orient, Phase::Plan, Phase::Execute, Phase::Verify] {
        let state = machine_at(phase);
        let (messages, _) = assemble(&state, &[], &pin(), None, None);
        let sys = system_of(&messages);
        assert!(
            sys.starts_with(BASE_SYSTEM),
            "{phase:?} system must start with BASE"
        );
        for rule in rules {
            assert!(sys.contains(rule), "{phase:?} missing rule: {rule}");
        }
    }
}

/// T2 — ordering Base → PinnedBuffer → Phase System; entity
/// abbreviation path (last two segments) when scope is populated.
#[test]
fn t2_pinned_buffer_ordering() {
    let state = machine();
    let (messages, _) = assemble(&state, &[], &pin(), None, None);
    let sys = system_of(&messages);
    let pos_base = sys.find(BASE_SYSTEM).unwrap();
    let pos_pin = sys.find("TASK ANCHOR [pinned").unwrap();
    let pos_phase = sys.find("Phase: ORIENT").unwrap();
    assert!(pos_base < pos_pin && pos_pin < pos_phase);
    assert!(sys.contains("Authorized entities: PENDING"));
    assert!(sys.contains("Budget: Nominal (7% used)"));

    let buffer = build_pinned_buffer(
        &state,
        &pin(),
        &[
            "crate::auth::token::validate".to_string(),
            "one::two".to_string(),
        ],
    );
    assert!(buffer.contains("token::validate"), "{buffer}");
    assert!(buffer.contains("one::two"), "{buffer}");
    assert!(!buffer.contains("PENDING"), "{buffer}");
    assert!(!buffer.contains("crate::auth"), "{buffer}");
}

/// T3 — phase prompts distinct with phase-specific keywords.
#[test]
fn t3_phase_prompts_distinct() {
    let prompts = [ORIENT_SYSTEM, PLAN_SYSTEM, EXECUTE_SYSTEM, VERIFY_SYSTEM];
    for (i, a) in prompts.iter().enumerate() {
        for (j, b) in prompts.iter().enumerate() {
            if i < j {
                assert_ne!(a, b, "prompts {i} and {j} must differ");
            }
        }
    }
    assert!(ORIENT_SYSTEM.contains("TaskPlan"));
    assert!(PLAN_SYSTEM.contains("ValidatedEditPlan"));
    assert!(EXECUTE_SYSTEM.contains("edit_file"));
    assert!(VERIFY_SYSTEM.contains("task_complete"));
    // phase_system_prompt maps to the same consts.
    assert_eq!(phase_system_prompt(Phase::Orient), ORIENT_SYSTEM);
    assert_eq!(phase_system_prompt(Phase::Plan), PLAN_SYSTEM);
    assert_eq!(phase_system_prompt(Phase::Execute), EXECUTE_SYSTEM);
    assert_eq!(phase_system_prompt(Phase::Verify), VERIFY_SYSTEM);
}

fn pinned_anchor(system: &str) -> &str {
    let marker = "TASK ANCHOR [pinned — do not ignore]:\n";
    let start = system.find(marker).unwrap() + marker.len();
    let end = system.find("\n\nSCOPE [pinned]:").unwrap();
    &system[start..end]
}

/// T4 — PinnedBuffer task anchor survives a phase transition
/// byte-identically (and the PENDING scope line persists).
#[test]
fn t4_pinned_survives_transition() {
    let root: PathBuf = std::env::temp_dir().join(format!("drop-prompt-t4-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let (conn, _path) = db::open_project(&root).unwrap();
    let config = test_config();
    let session = create_session_with_tiers(&conn, TASK, &root, &config, None).unwrap();
    let mut state = PhaseStateMachine::new(
        session.session_id,
        TASK.to_string(),
        &config.phases,
        &test_assignment(),
        test_tracer(),
    );

    let (before, _) = assemble(&state, &[], &pin(), None, None);
    execute_transition(
        &mut state,
        Phase::Plan,
        TransitionReason::NaturalCompletion,
        &conn,
    )
    .unwrap();
    let (after, _) = assemble(&state, &[], &pin(), None, None);

    assert_eq!(pinned_anchor(system_of(&before)), TASK);
    assert_eq!(
        pinned_anchor(system_of(&before)),
        pinned_anchor(system_of(&after))
    );
    assert!(system_of(&after).contains("Authorized entities: PENDING"));
    assert!(system_of(&after).contains("Phase: PLAN"));
    let _ = std::fs::remove_dir_all(&root);
}

/// T5 — PLAN assembly carries only its task context (TaskPlan
/// distillate), never foreign-phase history content.
#[test]
fn t5_plan_assembly_history_reset() {
    let state = machine_at(Phase::Plan);
    let foreign = vec![ChatMessage::user("ORIENT-SECRET-MARKER tool output")];
    let (clean, _) = assemble(&state, &[], &pin(), None, None);
    assert!(!joined(&clean).contains("ORIENT-SECRET-MARKER"));
    assert!(joined(&clean).contains("TaskPlan from analysis:"));
    // Control: the same message WOULD appear if passed as history —
    // the reset is the loop's per-phase history separation.
    let (with_hist, _) = assemble(&state, &foreign, &pin(), None, None);
    assert!(joined(&with_hist).contains("ORIENT-SECRET-MARKER"));
}

/// T7 — EXECUTE tool schema is exactly the 16-tool catalog
/// (including list_files, inherited from the ORIENT read set).
#[test]
fn t7_execute_tool_schema_exact_set() {
    let names: Vec<String> = tool_definitions_for(Phase::Execute)
        .iter()
        .map(|d| d.name.clone())
        .collect();
    assert_eq!(names.len(), ALL_TOOL_NAMES.len());
    for expected in ALL_TOOL_NAMES {
        assert!(names.iter().any(|n| n == expected), "missing {expected}");
    }
    assert!(names.iter().any(|n| n == "list_files"));
    // PLAN assembles to the tool-free schema cached at construction.
    let state = machine();
    assert_eq!(state.tool_schema_json(Phase::Plan), "[]");
}

/// T8 — token estimate is a conservative chars/3 of total content.
#[test]
fn t8_estimate_conservative_bounds() {
    for phase in [Phase::Orient, Phase::Plan, Phase::Execute, Phase::Verify] {
        let state = machine_at(phase);
        let (messages, estimate) = assemble(&state, &[], &pin(), None, None);
        let total: usize = messages.iter().map(|m| m.content.chars().count()).sum();
        let total_u32 = u32::try_from(total).unwrap();
        assert!(
            estimate >= total_u32 / 4,
            "{phase:?} estimate {estimate} < len/4"
        );
        assert!(
            estimate <= total_u32 / 2,
            "{phase:?} estimate {estimate} > len/2"
        );
    }
}

/// T9 — trim protocol: oversized history is cut (oldest pairs
/// first) until the estimate fits the phase window; System and
/// task context survive.
#[test]
fn t9_trim_protocol_fires() {
    let mut phases = test_config().phases;
    phases.execute_context_tokens = 2000;
    let mut state = machine_with(&phases);
    state.current_phase = Phase::Execute;
    let filler = "x".repeat(200);
    let history: Vec<ChatMessage> = (0..100)
        .map(|_| ChatMessage::user(filler.clone()))
        .collect();
    let (messages, estimate) = assemble(&state, &history, &pin(), None, None);
    assert!(estimate <= 2000, "estimate {estimate} over window");
    assert!(
        messages.len() < 102,
        "history not trimmed: {} messages",
        messages.len()
    );
    let sys = system_of(&messages);
    assert!(sys.starts_with(BASE_SYSTEM));
    assert!(sys.contains("TASK ANCHOR [pinned"));
    assert!(sys.contains(EXECUTE_SYSTEM));
    assert_eq!(messages[1].role, Role::User);
}

/// T10 — even under an impossible budget the System message keeps
/// Base + PinnedBuffer + phase prompt intact (task context is the
/// only casualty).
#[test]
fn t10_pinned_buffer_never_trimmed() {
    let mut phases = test_config().phases;
    phases.execute_context_tokens = 10;
    let mut state = machine_with(&phases);
    state.current_phase = Phase::Execute;
    let history: Vec<ChatMessage> = (0..20)
        .map(|_| ChatMessage::user("y".repeat(500)))
        .collect();
    let (messages, _) = assemble(&state, &history, &pin(), None, None);
    let sys = system_of(&messages);
    assert!(sys.starts_with(BASE_SYSTEM));
    assert!(sys.contains("TASK ANCHOR [pinned"));
    assert!(sys.contains(EXECUTE_SYSTEM));
    assert!(
        messages[1].content.is_empty(),
        "task ctx should truncate to empty"
    );
    assert_eq!(messages.len(), 2, "history must be fully trimmed");
}

/// T11 — EXECUTE task-context template: every marker replaced,
/// real node data present, transition header on first turn.
#[test]
fn t11_execute_template_markers_replaced() {
    let mut state = machine_at(Phase::Execute);
    state.plan_state.validated_edit_plan = Some(sample_plan());
    let (messages, _) = assemble(&state, &[], &pin(), None, None);
    let ctx = &messages[1].content;
    assert!(
        !ctx.contains('{') && !ctx.contains('}'),
        "markers left: {ctx}"
    );
    assert!(ctx.contains("crate::module0::entity0"), "{ctx}");
    assert!(ctx.contains("src/module0.rs"), "{ctx}");
    assert!(ctx.contains("crate::module0::tests::entity0_ok"), "{ctx}");
    assert!(ctx.contains("Topological order: 0"), "{ctx}");
    assert!(
        ctx.contains("ORIENT complete"),
        "transition header missing: {ctx}"
    );
    assert!(ctx.contains("ValidatedEditPlan ready, 1 nodes"), "{ctx}");
}

/// T13 — message-array structure: System, one User task context,
/// then the turn history verbatim; no extra User messages.
#[test]
fn t13_message_array_structure() {
    let mut state = machine_at(Phase::Execute);
    state.plan_state.validated_edit_plan = Some(sample_plan());
    let history = vec![
        ChatMessage::assistant("first answer"),
        ChatMessage {
            role: Role::Tool,
            content: "tool output".to_string(),
            tool_call_id: Some("call-1".to_string()),
            tool_calls: Vec::new(),
        },
    ];
    let (messages, _) = assemble(&state, &history, &pin(), None, None);
    assert_eq!(messages[0].role, Role::System);
    assert!(messages[0].content.starts_with(BASE_SYSTEM));
    assert_eq!(messages[1].role, Role::User);
    assert!(messages[1].content.contains("ValidatedEditPlan:"));
    assert_eq!(messages[2].role, Role::Assistant);
    assert_eq!(messages[2].content, "first answer");
    assert_eq!(messages[3].role, Role::Tool);
    let user_count = messages.iter().filter(|m| m.role == Role::User).count();
    assert_eq!(user_count, 1, "exactly one User (task context) message");
}

/// T14 — ORIENT prompt prohibitions match the mechanical scope
/// enforcement from 3.1.
#[test]
fn t14_orient_prohibitions_in_prompt() {
    assert!(ORIENT_SYSTEM.contains("edit_file"));
    assert!(ORIENT_SYSTEM.contains("create_file"));
    assert!(ORIENT_SYSTEM.contains("run_command"));
}
