#![allow(clippy::unwrap_used, clippy::panic, clippy::expect_used)]
//! Guide tests 8–11, 15 (loop parts) for the PHA main loop
//! (sub-phase 3.1) against the index-scripted mock:
//! ORIENT early completion, PLAN structured integration/failure,
//! EXECUTE→VERIFY on task_complete, budget exhaustion, and a
//! mock-level end-to-end session (file-change assertion deferred
//! to sub-phase 3.10 — tools are still the 2.4 stub registry).

mod common;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32};
use std::sync::Arc;

use agent_core::db;
use agent_core::trace::{create_session_with_tiers, SessionTiers};
use agent_core::types::SessionId;
use common::tool_fakes::*;
use common::*;
use knowledge::dfpep::DFPEPConfig;
use serde_json::{json, Value};
use session::ollama::llm::TokenSinks;
use session::pha::r#loop::run_session;
use session::pha::SessionLoopParams;
use session::pha::{LoopResult, PhaseStateMachine};
use session::toolcall::{stub_registry, Dispatcher};
use tools::ToolContext;

const MODEL: &str = "test-model-t3:latest";

fn text_action(text: &str) -> MockAction {
    MockAction::Ndjson {
        lines: vec![text_chunk(MODEL, text), finish_line(MODEL, 10, 5)],
        chunk_delay_ms: 0,
    }
}

fn tool_action(name: &str, arguments: Value) -> MockAction {
    MockAction::Ndjson {
        lines: vec![
            tool_chunk(MODEL, name, arguments),
            finish_line(MODEL, 10, 5),
        ],
        chunk_delay_ms: 0,
    }
}

fn chat_action(content: &str, prompt_tokens: u64, completion_tokens: u64) -> MockAction {
    let body = json!({
        "model": MODEL,
        "message": {"role": "assistant", "content": content},
        "done": true,
        "prompt_eval_count": prompt_tokens,
        "eval_count": completion_tokens,
    });
    MockAction::Ndjson {
        lines: vec![body.to_string()],
        chunk_delay_ms: 0,
    }
}

fn taskplan_text() -> String {
    "I have identified the relevant entities.\n\n```json\n\
     {\"target_entities\": [\"crate::module0::entity0\"], \
      \"dependency_entities\": [], \
      \"test_entities\": [\"crate::module0::tests::entity0_ok\"], \
      \"risk_flags\": [], \
      \"estimated_complexity\": \"Simple\"}\n```"
        .to_string()
}

fn valid_plan_json() -> String {
    json!({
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
    })
    .to_string()
}

/// ORIENT text → PLAN structured → EXECUTE edit/test/task_complete
/// → VERIFY task_complete. Extra text actions absorb retries.
fn full_cycle_actions() -> Vec<MockAction> {
    vec![
        text_action(&taskplan_text()),
        chat_action(&valid_plan_json(), 100, 50),
        tool_action(
            "edit_file",
            json!({"file_path": "src/module0.rs", "old_text": "a", "new_text": "b"}),
        ),
        tool_action("run_tests", json!({"scope": "file"})),
        tool_action("task_complete", json!({"summary": "added hello_world"})),
        tool_action("task_complete", json!({"summary": "verified"})),
        text_action("ok"),
        text_action("ok"),
    ]
}

struct Harness {
    root: PathBuf,
    conn: rusqlite::Connection,
    state: PhaseStateMachine,
    client: Arc<session::ollama::llm::LLMClient>,
    dispatcher: Dispatcher,
    ctx: ToolContext,
    budget: Arc<std::sync::Mutex<agent_core::types::BudgetTracker>>,
    params: SessionLoopParams,
    session_id: SessionId,
}

async fn setup(tag: &str, actions: Vec<MockAction>, budget_tokens: u32) -> Harness {
    let root = std::env::temp_dir().join(format!("drop-pha-loop-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let (conn, _path) = db::open_project(&root).unwrap();
    let config = test_config();
    let assignment = test_assignment();
    let tiers = SessionTiers {
        tier1_model: assignment.tier1_model.clone(),
        tier2_model: assignment.tier2_model.clone(),
        tier3_model: assignment.tier3_model.clone(),
    };
    let session = create_session_with_tiers(
        &conn,
        "add a hello_world function",
        &root,
        &config,
        Some(&tiers),
    )
    .unwrap();
    let mock = MockServer::spawn(actions).await;
    let tracer = test_tracer();
    let budget = test_budget(budget_tokens);
    let client = build_client(
        mock.addr(),
        "0.17.3",
        &config,
        Arc::clone(&budget),
        tracer.clone(),
        TokenSinks::default(),
    );
    let dispatcher = Dispatcher::with_mvp_defaults(stub_registry(), tracer.clone(), true);
    let ctx = ToolContext {
        session_id: session.session_id,
        project_root: root.clone(),
        tracer: tracer.clone(),
        turn: Arc::new(AtomicU32::new(1)),
    };
    let state = PhaseStateMachine::new(
        session.session_id,
        "add a hello_world function to src/module0.rs".to_string(),
        &config.phases,
        &assignment,
        tracer,
    );
    let params = SessionLoopParams {
        max_rounds: 10,
        max_content_chars: max_content_chars(),
        plan_max_corrections: 1,
        dfpep_config: DFPEPConfig::from_knowledge(&config.knowledge),
        checkpoint_interval_turns: config.phases.checkpoint_interval_turns,
        budget_config: config.budget.clone(),
        sim_runner: Arc::new(session::pha::sim::SIMRunner::with_stubs(
            Arc::clone(&state.tracer),
            config.phases.sim_budget_ms,
            config.phases.checkpoint_interval_turns,
            session::pha::sim::pevg::PevgConfig::from_phases(&config.phases),
            session::pha::sim::TeccsConfig::from_phases(&config.phases),
            session::pha::sim::RetryPolicy::from_phases(&config.phases),
            session::pha::sim::PlanAnchorConfig::from_phases(&config.phases),
            session::pha::sim::MlldConfig::from_phases(&config.phases),
            session::pha::sim::PreflightConfig::from_phases(&config.phases),
        )),
        embedding_provider: None,
        preflight_gate: session::pha::sim::PreflightGate::from_phases(&config.phases),
        cancel: Arc::new(AtomicBool::new(false)),
    };
    Harness {
        root,
        conn,
        state,
        client,
        dispatcher,
        ctx,
        budget,
        params,
        session_id: session.session_id,
    }
}

impl Harness {
    async fn run(&mut self) -> LoopResult {
        run_session(
            &mut self.state,
            &self.conn,
            &self.client,
            &self.dispatcher,
            &self.ctx,
            &self.budget,
            &self.params,
        )
        .await
    }

    fn session_row(&self) -> (String, String, i64, i64, String, String, String) {
        self.conn
            .query_row(
                "SELECT status, phase, total_turns, tokens_used, \
                 tier1_model, tier2_model, tier3_model \
                 FROM sessions WHERE session_id = ?1",
                rusqlite::params![self.session_id.to_string()],
                |row| {
                    Ok((
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                        row.get(5)?,
                        row.get(6)?,
                    ))
                },
            )
            .unwrap()
    }

    fn cleanup(&self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

/// T8 — ORIENT completes on turn 1 when the TaskPlan extracts.
#[tokio::test]
async fn t8_orient_completes_early() {
    let mut harness = setup("t8", full_cycle_actions(), 100_000).await;
    let result = harness.run().await;
    assert_eq!(result, LoopResult::TaskComplete);
    assert_eq!(harness.state.turn_counters.orient_turns, 1);
    assert_eq!(harness.state.phase_history[0].turns_used, 1);
    assert!(harness.state.orient_state.task_plan.is_some());
    harness.cleanup();
}

/// T9 — PLAN structured failure (all attempts invalid) halts Failed.
#[tokio::test]
async fn t9_plan_failure_halts() {
    let invalid = json!({"hello": "world"}).to_string();
    let mut actions = vec![text_action(&taskplan_text())];
    for _ in 0..8 {
        actions.push(chat_action(&invalid, 50, 20));
    }
    let mut harness = setup("t9", actions, 100_000).await;
    let result = harness.run().await;
    assert_eq!(result, LoopResult::Failed);
    assert_eq!(harness.state.plan_state.structured_attempts, 3);
    assert!(harness.state.plan_state.validated_edit_plan.is_none());
    let (status, ..) = harness.session_row();
    assert_eq!(status, "FAILED");
    let plans: i64 = harness
        .conn
        .query_row("SELECT COUNT(*) FROM task_plans", [], |row| row.get(0))
        .unwrap();
    assert_eq!(plans, 0);
    harness.cleanup();
}

/// T10 — EXECUTE transitions to VERIFY on accepted task_complete.
#[tokio::test]
async fn t10_execute_task_complete_to_verify() {
    let mut harness = setup("t10", full_cycle_actions(), 100_000).await;
    let result = harness.run().await;
    assert_eq!(result, LoopResult::TaskComplete);
    assert_eq!(harness.state.phase_history.len(), 4);
    let execute = &harness.state.phase_history[2];
    assert_eq!(execute.phase, agent_core::types::Phase::Execute);
    assert!(execute.exited_at.is_some());
    assert_eq!(
        execute.transition_reason,
        Some(session::pha::state::TransitionReason::NaturalCompletion)
    );
    harness.cleanup();
}

/// T11 — tiny budget exhausts mid-loop: BudgetExhausted result.
#[tokio::test]
async fn t11_budget_exhaustion_stops_loop() {
    let mut harness = setup("t11", full_cycle_actions(), 30).await;
    let result = harness.run().await;
    assert_eq!(result, LoopResult::BudgetExhausted);
    assert_eq!(harness.session_row().0, "HALTED");
    harness.cleanup();
}

/// T15 — mock end-to-end: full cycle completes and persists.
#[tokio::test]
async fn t15_mock_e2e_full_cycle() {
    let mut harness = setup("t15", full_cycle_actions(), 100_000).await;
    let result = harness.run().await;
    assert_eq!(result, LoopResult::TaskComplete);
    assert!(harness.state.plan_state.validated_edit_plan.is_some());
    assert_eq!(harness.state.phase_history.len(), 4);
    assert!(harness
        .state
        .phase_history
        .iter()
        .all(|record| record.exited_at.is_some()));

    let plans: i64 = harness
        .conn
        .query_row("SELECT COUNT(*) FROM task_plans", [], |row| row.get(0))
        .unwrap();
    assert_eq!(plans, 1, "validated plan stored in task_plans");

    let (status, phase, turns, tokens, t1, t2, t3) = harness.session_row();
    assert_eq!(status, "COMPLETED");
    assert_eq!(phase, "VERIFY");
    assert!(turns >= 4, "total_turns persists across phases: {turns}");
    assert!(tokens > 0, "tokens_used persists: {tokens}");
    let assignment = test_assignment();
    assert_eq!(t1, assignment.tier1_model);
    assert_eq!(t2, assignment.tier2_model);
    assert_eq!(t3, assignment.tier3_model);
    harness.cleanup();
}
