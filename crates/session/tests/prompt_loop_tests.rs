#![allow(clippy::unwrap_used, clippy::panic, clippy::expect_used)]
//! Guide tests 6, 12, 15 for prompt injection (sub-phase 3.2)
//! against the index-scripted mock: PLAN wire format (tools field
//! omitted), prompt_version stored at session creation, and the
//! full-session system-prompt sequence across all four phases.

mod common;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32};
use std::sync::Arc;

use agent_core::db;
use agent_core::prompts::{BASE_SYSTEM, CURRENT_PROMPT_VERSION};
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
    mock: MockServer,
}

async fn setup(tag: &str, actions: Vec<MockAction>, budget_tokens: u32) -> Harness {
    let root = std::env::temp_dir().join(format!("drop-prompt-loop-{tag}-{}", std::process::id()));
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
        mock,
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

    /// Parsed JSON bodies of every /api/chat request, in order.
    fn chat_bodies(&self) -> Vec<Value> {
        self.mock
            .recorded()
            .into_iter()
            .filter(|r| r.path.contains("/api/chat"))
            .filter_map(|r| serde_json::from_str(&r.body).ok())
            .collect()
    }
}

async fn run_full_cycle(tag: &str) -> (Harness, Vec<Value>) {
    let mut harness = setup(tag, full_cycle_actions(), 1_000_000).await;
    let result = harness.run().await;
    assert_eq!(result, LoopResult::TaskComplete);
    let bodies = harness.chat_bodies();
    (harness, bodies)
}

fn system_content(body: &Value) -> String {
    body["messages"][0]["content"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

fn all_user_content(body: &Value) -> String {
    body["messages"]
        .as_array()
        .map(|msgs| {
            msgs.iter()
                .filter(|m| m["role"] == "user")
                .filter_map(|m| m["content"].as_str())
                .collect::<Vec<_>>()
                .join("\n")
        })
        .unwrap_or_default()
}

/// T6 — PLAN requests omit the `tools` field entirely on the wire
/// (structured-format requests carry `format`, never `tools`).
#[tokio::test]
async fn t6_plan_request_omits_tools_field() {
    let (harness, bodies) = run_full_cycle("t6").await;
    let plan_bodies: Vec<&Value> = bodies
        .iter()
        .filter(|b| b.get("format").is_some())
        .collect();
    assert!(
        !plan_bodies.is_empty(),
        "expected a PLAN structured request"
    );
    for body in &plan_bodies {
        assert!(
            body.get("tools").is_none(),
            "PLAN body must omit tools: {body}"
        );
    }
    // Non-PLAN phases do carry tools (the field is request-level).
    let tool_bodies = bodies.iter().filter(|b| b.get("tools").is_some()).count();
    assert!(
        tool_bodies >= 2,
        "expected tool-bearing requests, got {tool_bodies}"
    );
    let _ = std::fs::remove_dir_all(&harness.root);
}

/// T12 — prompt_version is stored on the session row at creation.
#[tokio::test]
async fn t12_prompt_version_stored() {
    let harness = setup("t12", vec![], 1_000_000).await;
    let version: i64 = harness
        .conn
        .query_row(
            "SELECT prompt_version FROM sessions WHERE session_id = ?1",
            rusqlite::params![harness.session_id.to_string()],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(version, CURRENT_PROMPT_VERSION);
    assert_ne!(version, 0);
    let _ = std::fs::remove_dir_all(&harness.root);
}

/// T15 — full session prompt sequence: every request carries the
/// Base System + PinnedBuffer, phase prompts switch immediately at
/// transitions, and task contexts carry the distilled outputs.
#[tokio::test]
async fn t15_full_session_prompt_sequence() {
    let (harness, bodies) = run_full_cycle("t15").await;
    assert!(!bodies.is_empty());

    #[derive(Debug, PartialEq, Eq, Clone, Copy)]
    enum Segment {
        Orient,
        Plan,
        Execute,
        Verify,
    }
    let classify = |body: &Value| {
        if body.get("format").is_some() {
            Segment::Plan
        } else {
            let sys = system_content(body);
            if sys.contains("Phase: ORIENT") {
                Segment::Orient
            } else if sys.contains("Phase: EXECUTE") {
                Segment::Execute
            } else if sys.contains("Phase: VERIFY") {
                Segment::Verify
            } else {
                panic!("unclassified request system prompt: {sys}");
            }
        }
    };
    let segments: Vec<Segment> = bodies.iter().map(&classify).collect();
    let first = |seg: Segment| segments.iter().position(|s| *s == seg);
    let last = |seg: Segment| segments.iter().rposition(|s| *s == seg);
    let (o, p, e, v) = (
        first(Segment::Orient).expect("ORIENT requests"),
        first(Segment::Plan).expect("PLAN request"),
        first(Segment::Execute).expect("EXECUTE requests"),
        first(Segment::Verify).expect("VERIFY request"),
    );
    assert!(
        o < p && p < e && e < v,
        "phase segments out of order: {segments:?}"
    );
    assert_eq!(segments.iter().filter(|s| **s == Segment::Plan).count(), 1);
    assert_eq!(last(Segment::Verify), Some(bodies.len() - 1));

    for (body, seg) in bodies.iter().zip(&segments) {
        let sys = system_content(body);
        assert!(
            sys.starts_with(BASE_SYSTEM),
            "system must start with BASE: {seg:?}"
        );
        assert!(
            sys.contains("TASK ANCHOR [pinned"),
            "pinned buffer missing: {seg:?}"
        );
        match seg {
            Segment::Orient => {
                assert!(
                    !sys.contains("task_complete"),
                    "ORIENT leaked task_complete"
                );
                assert!(
                    !sys.contains("apply the ValidatedEditPlan"),
                    "ORIENT leaked EXECUTE prompt"
                );
                assert!(all_user_content(body).contains("Task: add a hello_world"));
            }
            Segment::Plan => {
                assert!(body.get("format").is_some());
                assert!(body.get("tools").is_none());
                let users = all_user_content(body);
                assert!(users.contains("TaskPlan from analysis:"));
                assert!(users.contains("crate::module0::entity0"));
                assert!(
                    !users.contains("tool_calls"),
                    "PLAN saw ORIENT tool history"
                );
            }
            Segment::Execute => {
                assert!(body.get("tools").is_some());
                let users = all_user_content(body);
                assert!(users.contains("CURRENT NODE (1 of"));
                assert!(users.contains("crate::module0::entity0"));
            }
            Segment::Verify => {
                let users = all_user_content(body);
                assert!(
                    users.contains("nodes edited"),
                    "VERIFY summary missing: {users}"
                );
                assert!(
                    users.contains("src/module0.rs"),
                    "VERIFY files missing: {users}"
                );
            }
        }
    }
    let _ = std::fs::remove_dir_all(&harness.root);
}
