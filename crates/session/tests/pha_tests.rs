#![allow(clippy::unwrap_used, clippy::panic, clippy::expect_used)]
//! Guide tests 1–7, 11–14 for the PHA phase state machine
//! (sub-phase 3.1): transitions, turn limits, tool scoping,
//! schema caching, context configs, TaskPlan extraction, budget
//! states, phase history, SQLite updates, orphan sweep.

mod common;

use std::path::PathBuf;
use std::sync::atomic::AtomicU32;
use std::sync::Arc;

use agent_core::config::PhasesConfig;
use agent_core::db;
use agent_core::types::{
    BudgetState, BudgetTracker, ExtractionStrategy, Phase, SessionId, TaskComplexity,
};
use common::*;
use serde_json::json;
use session::ollama::llm::ParsedToolCall;
use session::pha::extract::extract_task_plan;
use session::pha::state::{PhaseStateMachine, TransitionReason};
use session::pha::transitions::{derive_budget_state, execute_transition, refresh_budget_state};
use session::toolcall::dispatch::ToolCallOutcome;
use session::toolcall::{schemas::authorized_tools, stub_registry, Dispatcher};
use tools::ToolContext;
use uuid::Uuid;

fn temp_root(tag: &str) -> PathBuf {
    std::env::temp_dir().join(format!("drop-pha-{tag}-{}", std::process::id()))
}

fn machine(session_id: SessionId) -> PhaseStateMachine {
    let config = test_config();
    PhaseStateMachine::new(
        session_id,
        "add a hello_world function".to_string(),
        &config.phases,
        &test_assignment(),
        test_tracer(),
    )
}

/// T1 — phase transitions are sequential; history records completions.
#[test]
fn t1_transitions_are_sequential() {
    let root = temp_root("t1");
    std::fs::create_dir_all(&root).unwrap();
    let (conn, _path) = db::open_project(&root).unwrap();
    let mut state = machine(SessionId::new());
    assert_eq!(state.current_phase, Phase::Orient);
    execute_transition(
        &mut state,
        Phase::Plan,
        TransitionReason::NaturalCompletion,
        &conn,
    )
    .unwrap();
    assert_eq!(state.current_phase, Phase::Plan);
    execute_transition(
        &mut state,
        Phase::Execute,
        TransitionReason::NaturalCompletion,
        &conn,
    )
    .unwrap();
    execute_transition(
        &mut state,
        Phase::Verify,
        TransitionReason::NaturalCompletion,
        &conn,
    )
    .unwrap();
    assert_eq!(state.current_phase, Phase::Verify);
    assert_eq!(state.phase_history.len(), 4);
    for record in &state.phase_history[..3] {
        assert!(
            record.exited_at.is_some(),
            "completed records have exit time"
        );
        assert_eq!(
            record.transition_reason,
            Some(TransitionReason::NaturalCompletion)
        );
    }
    assert!(state.phase_history[3].exited_at.is_none());
    let _ = std::fs::remove_dir_all(&root);
}

/// T2 — turn counter increments and the limit blocks further turns.
#[test]
fn t2_turn_counter_enforces_limit() {
    let phases = PhasesConfig {
        orient_max_turns: 3,
        ..PhasesConfig::default()
    };
    let config = test_config();
    let mut state = PhaseStateMachine::new(
        SessionId::new(),
        "task".to_string(),
        &phases,
        &test_assignment(),
        test_tracer(),
    );
    let _ = config;
    for _ in 0..3 {
        assert!(!state.at_turn_limit(), "turns remain before the limit");
        state.turn_counters.increment(Phase::Orient);
    }
    assert_eq!(state.turn_counters.orient_turns, 3);
    assert!(
        state.at_turn_limit(),
        "4th turn must be refused by the loop guard"
    );
}

/// T3 — phase-scoped tool availability + scope violation is a tool result.
#[test]
fn t3_phase_scoped_tool_availability() {
    assert!(!authorized_tools(Phase::Orient).contains(&"task_complete"));
    assert!(authorized_tools(Phase::Execute).contains(&"task_complete"));
    assert!(authorized_tools(Phase::Orient).contains(&"search_code"));
    assert!(!authorized_tools(Phase::Orient).contains(&"edit_file"));

    let tracer = test_tracer();
    let dispatcher = Dispatcher::with_mvp_defaults(stub_registry(), tracer.clone(), true);
    let ctx = ToolContext {
        session_id: SessionId::new(),
        project_root: PathBuf::from("."),
        tracer,
        turn: Arc::new(AtomicU32::new(1)),
    };
    let call = ParsedToolCall {
        call_id: Uuid::new_v4(),
        tool_name: "edit_file".to_string(),
        raw_arguments_json: json!({"file_path": "src/a.rs", "new_text": "x"}).to_string(),
        arguments: json!({"file_path": "src/a.rs", "new_text": "x"}),
    };
    let outcome = dispatcher.dispatch(&call, Phase::Orient, 1, &ctx);
    assert!(
        matches!(outcome, ToolCallOutcome::PhaseViolation { .. }),
        "ORIENT edit_file must be a phase violation, got {outcome:?}"
    );
}

/// T4 — tool schema JSON is cached byte-identical and valid.
#[test]
fn t4_tool_schema_caching() {
    let state = machine(SessionId::new());
    let first = state.tool_schema_json(Phase::Execute).to_string();
    let second = state.tool_schema_json(Phase::Execute).to_string();
    assert_eq!(first, second);
    assert!(first.contains("edit_file"), "execute schema: {first}");
    let parsed: serde_json::Value = serde_json::from_str(&first).unwrap();
    assert!(parsed.is_array());
    assert_eq!(state.tool_schema_json(Phase::Plan), "[]");
    assert!(state
        .tool_schema_json(Phase::Orient)
        .contains("search_code"));
}

/// T5 — per-phase model + context window configuration.
#[test]
fn t5_context_configs_per_phase() {
    let assignment = test_assignment();
    let config = test_config();
    let state = PhaseStateMachine::new(
        SessionId::new(),
        "task".to_string(),
        &config.phases,
        &assignment,
        test_tracer(),
    );
    assert_eq!(state.model_for_phase(Phase::Orient), assignment.tier1_model);
    assert_eq!(state.model_for_phase(Phase::Plan), assignment.tier2_model);
    // 4.4: EXECUTE normally runs Tier 2 (retry rule escalates to
    // Tier 3 via pending_model_escalation / tier_model).
    assert_eq!(
        state.model_for_phase(Phase::Execute),
        assignment.tier2_model
    );
    assert_eq!(state.tier_model(3), Some(assignment.tier3_model.as_str()));
    assert_eq!(state.model_for_phase(Phase::Verify), assignment.tier1_model);
    assert_eq!(
        state.context_tokens_for_phase(Phase::Orient),
        config.phases.orient_context_tokens
    );
    assert_eq!(
        state.context_tokens_for_phase(Phase::Plan),
        config.phases.plan_context_tokens
    );
    assert_eq!(
        state.context_tokens_for_phase(Phase::Execute),
        config.phases.execute_context_tokens
    );
    assert_eq!(
        state.context_tokens_for_phase(Phase::Verify),
        config.phases.verify_context_tokens
    );
    assert_eq!(config.phases.orient_context_tokens, 8000);
    assert_eq!(config.phases.plan_context_tokens, 12000);
    assert_eq!(config.phases.execute_context_tokens, 16000);
    assert_eq!(config.phases.verify_context_tokens, 4000);
}

/// T6 — TaskPlan extraction from a fenced JSON block.
#[test]
fn t6_taskplan_extraction_json_block() {
    let text = "Analysis complete.\n\n```json\n\
        {\"target_entities\": [\"auth::token::validate\"], \
         \"dependency_entities\": [\"auth::session::create\"], \
         \"test_entities\": [\"auth::tests::validate_ok\"], \
         \"risk_flags\": [\"database migration needed\"], \
         \"estimated_complexity\": \"Simple\", \
         \"ambiguities\": [\"token expiry unclear\"]}\n```\nDone.";
    let conn = db::open_in_memory().unwrap();
    let outcome = extract_task_plan(text, SessionId::new(), "fix validate", &conn);
    assert_eq!(outcome.strategy, ExtractionStrategy::JsonBlock);
    let plan = &outcome.plan;
    assert_eq!(
        plan.target_entities,
        vec!["auth::token::validate".to_string()]
    );
    assert_eq!(
        plan.dependency_entities,
        vec!["auth::session::create".to_string()]
    );
    assert_eq!(plan.estimated_complexity, TaskComplexity::Simple);
    assert!(plan.has_database_changes);
}

/// T7 — TaskPlan extraction falls back to heuristics.
#[test]
fn t7_taskplan_extraction_heuristic() {
    let text = "I examined crate::module::entity and src/auth.rs closely. \
                auth::token::validate is central; auth::tests::token_tests cover it.";
    let conn = db::open_in_memory().unwrap();
    let outcome = extract_task_plan(text, SessionId::new(), "auth work", &conn);
    assert_eq!(outcome.strategy, ExtractionStrategy::Heuristic);
    let plan = &outcome.plan;
    assert!(
        plan.target_entities
            .iter()
            .any(|t| t == "crate::module::entity"),
        "targets: {:?}",
        plan.target_entities
    );
    assert!(
        plan.target_entities.iter().any(|t| t == "src/auth.rs"),
        "targets: {:?}",
        plan.target_entities
    );
    assert_eq!(plan.estimated_complexity, TaskComplexity::Moderate);
    assert!(
        plan.ambiguities.iter().any(|a| a.contains("heuristic")),
        "ambiguities: {:?}",
        plan.ambiguities
    );
}

/// T11 (pure part) — budget state derivation + history transitions.
#[test]
fn t11_budget_state_transitions() {
    assert_eq!(derive_budget_state(0, 5000), BudgetState::Nominal);
    assert_eq!(derive_budget_state(2999, 5000), BudgetState::Nominal);
    assert_eq!(derive_budget_state(3000, 5000), BudgetState::Warning);
    assert_eq!(derive_budget_state(4000, 5000), BudgetState::Critical);
    assert_eq!(derive_budget_state(5000, 5000), BudgetState::Exhausted);
    assert_eq!(derive_budget_state(0, 0), BudgetState::Exhausted);

    let mut tracker = BudgetTracker {
        task_budget: 5000,
        tokens_used: 0,
        current_state: BudgetState::Nominal,
        state_history: Vec::new(),
        circuit_breaker: Default::default(),
    };
    assert_eq!(refresh_budget_state(&mut tracker, 1), BudgetState::Nominal);
    tracker.tokens_used = 3000;
    assert_eq!(refresh_budget_state(&mut tracker, 2), BudgetState::Warning);
    assert_eq!(refresh_budget_state(&mut tracker, 2), BudgetState::Warning);
    assert_eq!(
        tracker.state_history.len(),
        1,
        "no duplicate history entries"
    );
    tracker.tokens_used = 5000;
    assert_eq!(
        refresh_budget_state(&mut tracker, 3),
        BudgetState::Exhausted
    );
    assert_eq!(tracker.state_history.len(), 2);
}

/// T12 — phase history is complete after a full cycle.
#[test]
fn t12_phase_history_complete() {
    let root = temp_root("t12");
    std::fs::create_dir_all(&root).unwrap();
    let (conn, _path) = db::open_project(&root).unwrap();
    let mut state = machine(SessionId::new());
    state.orient_state.task_plan = Some(
        extract_task_plan(
            "crate::module::entity is the target in src/lib.rs",
            state.session_id,
            "task",
            &conn,
        )
        .plan,
    );
    for _ in 0..2 {
        state.turn_counters.increment(Phase::Orient);
    }
    state.record_tokens(Phase::Orient, 3200);
    execute_transition(
        &mut state,
        Phase::Plan,
        TransitionReason::NaturalCompletion,
        &conn,
    )
    .unwrap();
    state.turn_counters.increment(Phase::Plan);
    state.record_tokens(Phase::Plan, 2100);
    execute_transition(
        &mut state,
        Phase::Execute,
        TransitionReason::NaturalCompletion,
        &conn,
    )
    .unwrap();
    for _ in 0..3 {
        state.turn_counters.increment(Phase::Execute);
    }
    state.record_tokens(Phase::Execute, 5000);
    execute_transition(
        &mut state,
        Phase::Verify,
        TransitionReason::NaturalCompletion,
        &conn,
    )
    .unwrap();

    assert_eq!(state.phase_history.len(), 4);
    let orient = &state.phase_history[0];
    assert!(orient.exited_at.is_some());
    assert_eq!(orient.turns_used, 2);
    assert_eq!(orient.tokens_used, 3200);
    assert!(
        orient.output_summary.contains("TaskPlan"),
        "{}",
        orient.output_summary
    );
    let plan = &state.phase_history[1];
    assert_eq!(plan.turns_used, 1);
    assert_eq!(plan.tokens_used, 2100);
    let execute = &state.phase_history[2];
    assert_eq!(execute.turns_used, 3);
    assert_eq!(execute.tokens_used, 5000);
    let _ = std::fs::remove_dir_all(&root);
}
