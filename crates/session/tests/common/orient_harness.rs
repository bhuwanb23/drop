//! Shared ORIENT loop-test harness (sub-phase 3.4): scripted mock
//! actions + indexed-fixture session runner used by orient_tests.rs.
//! Split out of that file for the ≤400-line rule.

use std::sync::atomic::{AtomicBool, AtomicU32};
use std::sync::{Arc, Mutex};

use agent_core::config::Config;
use agent_core::db;
use agent_core::types::BudgetTracker;
use knowledge::dfpep::DFPEPConfig;
use serde_json::{json, Value};
use session::ollama::llm::{LLMClient, TokenSinks};
use session::pha::r#loop::run_session;
use session::pha::{LoopResult, PhaseStateMachine, SessionLoopParams};
use session::toolcall::Dispatcher;
use tools::ToolContext;

use super::tool_fixture::{entity_pair, fixture, Fixture, INDEXED_FILES};
use super::{
    build_client, finish_line, test_assignment, test_budget, test_config, text_chunk, tool_chunk,
    MockAction, MockServer,
};

const MODEL: &str = "test-model-t3:latest";

pub fn text_action(text: &str) -> MockAction {
    MockAction::Ndjson {
        lines: vec![text_chunk(MODEL, text), finish_line(MODEL, 10, 5)],
        chunk_delay_ms: 0,
    }
}

pub fn tool_action(name: &str, arguments: Value) -> MockAction {
    tools_action(&[(name, arguments)])
}

pub fn tools_action(calls: &[(&str, Value)]) -> MockAction {
    let mut lines: Vec<String> = calls
        .iter()
        .map(|(name, arguments)| tool_chunk(MODEL, name, arguments.clone()))
        .collect();
    lines.push(finish_line(MODEL, 10, 5));
    MockAction::Ndjson {
        lines,
        chunk_delay_ms: 0,
    }
}

fn chat_action(content: &str) -> MockAction {
    let body = json!({
        "model": MODEL,
        "message": {"role": "assistant", "content": content},
        "done": true,
        "prompt_eval_count": 100,
        "eval_count": 50,
    });
    MockAction::Ndjson {
        lines: vec![body.to_string()],
        chunk_delay_ms: 0,
    }
}

/// Trailing PLAN attempts (invalid structured output → halt).
pub fn plan_tail() -> Vec<MockAction> {
    (0..6).map(|_| chat_action("{}")).collect()
}

pub struct Harness {
    pub fx: Fixture,
    pub conn: rusqlite::Connection,
    pub config: Config,
    pub state: PhaseStateMachine,
    pub client: Option<Arc<LLMClient>>,
    pub dispatcher: Dispatcher,
    pub ctx: ToolContext,
    pub budget: Arc<Mutex<BudgetTracker>>,
    pub params: SessionLoopParams,
    pub mock: Option<MockServer>,
}

pub async fn setup(tag: &str, task: &str, orient_max: Option<u8>) -> Harness {
    setup_files(tag, task, orient_max, &INDEXED_FILES).await
}

pub async fn setup_files(
    tag: &str,
    task: &str,
    orient_max: Option<u8>,
    files: &[(&str, &str)],
) -> Harness {
    setup_impl(tag, task, orient_max, None, None, files).await
}

/// EXECUTE-focused setup with phase-config overrides (3.6).
pub async fn setup_execute(
    tag: &str,
    task: &str,
    files: &[(&str, &str)],
    execute_max: u8,
    checkpoint_interval: u8,
) -> Harness {
    setup_impl(
        tag,
        task,
        None,
        Some(execute_max),
        Some(checkpoint_interval),
        files,
    )
    .await
}

async fn setup_impl(
    tag: &str,
    task: &str,
    orient_max: Option<u8>,
    execute_max: Option<u8>,
    checkpoint_interval: Option<u8>,
    files: &[(&str, &str)],
) -> Harness {
    let fx = fixture(tag, true, files);
    let conn = db::open(&fx.db_path).unwrap();
    let mut config = test_config();
    if let Some(max) = orient_max {
        config.phases.orient_max_turns = max;
    }
    if let Some(max) = execute_max {
        config.phases.execute_max_turns = max;
    }
    if let Some(interval) = checkpoint_interval {
        config.phases.checkpoint_interval_turns = interval;
    }
    let assignment = test_assignment();
    let dispatcher = fx.dispatcher();
    let ctx = ToolContext {
        session_id: fx.session_id,
        project_root: fx.dir.clone(),
        tracer: Arc::clone(&fx.tracer),
        turn: Arc::new(AtomicU32::new(1)),
    };
    let state = PhaseStateMachine::new(
        fx.session_id,
        task.to_string(),
        &config.phases,
        &assignment,
        Arc::clone(&fx.tracer),
    );
    let params = SessionLoopParams {
        max_rounds: 10,
        max_content_chars: super::tool_fakes::max_content_chars(),
        plan_max_corrections: 1,
        dfpep_config: DFPEPConfig::from_knowledge(&config.knowledge),
        checkpoint_interval_turns: config.phases.checkpoint_interval_turns,
        budget_config: config.budget.clone(),
        sim_runner: Arc::new(session::pha::sim::SIMRunner::with_stubs(
            Arc::clone(&fx.tracer),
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
        preflight_gate: Arc::clone(&fx.services.preflight_gate),
        cancel: Arc::new(AtomicBool::new(false)),
    };
    Harness {
        fx,
        conn,
        config,
        state,
        client: None,
        dispatcher,
        ctx,
        budget: test_budget(100_000),
        params,
        mock: None,
    }
}

impl Harness {
    /// Spawn the mock with `actions` and (re)build the client.
    pub async fn script(&mut self, actions: Vec<MockAction>) {
        let mock = MockServer::spawn(actions).await;
        self.client = Some(build_client(
            mock.addr(),
            "0.17.3",
            &self.config,
            Arc::clone(&self.budget),
            Arc::clone(&self.fx.tracer),
            TokenSinks::default(),
        ));
        self.mock = Some(mock);
    }

    pub fn names(&self, needle: &str) -> (String, String) {
        let conn = self.fx.services.conn.lock().unwrap();
        entity_pair(&conn, needle)
    }

    pub async fn run(&mut self) -> LoopResult {
        run_session(
            &mut self.state,
            &self.conn,
            self.client.as_ref().unwrap(),
            &self.dispatcher,
            &self.ctx,
            &self.budget,
            &self.params,
        )
        .await
    }

    pub fn bodies(&self) -> String {
        self.mock
            .as_ref()
            .unwrap()
            .request_bodies()
            .iter()
            .map(Value::to_string)
            .collect::<Vec<_>>()
            .join("\n")
    }

    pub fn trace_count(&self, action_type: &str) -> i64 {
        self.conn
            .query_row(
                "SELECT COUNT(*) FROM action_trace WHERE action_type = ?1",
                rusqlite::params![action_type],
                |row| row.get(0),
            )
            .unwrap()
    }

    pub fn complete_payload(&self) -> String {
        self.conn
            .query_row(
                "SELECT payload FROM action_trace \
                 WHERE action_type = 'ORIENT_COMPLETE' LIMIT 1",
                [],
                |row| row.get::<_, String>(0),
            )
            .unwrap()
    }

    pub fn cleanup(&self) {
        self.fx.cleanup();
    }
}

/// One non-streaming structured response (chat envelope body).
pub fn structured_action(content: &str) -> MockAction {
    let body = serde_json::json!({
        "model": MODEL,
        "message": {"role": "assistant", "content": content},
        "done": true,
        "prompt_eval_count": 100,
        "eval_count": 40
    })
    .to_string();
    MockAction::Ndjson {
        lines: vec![body],
        chunk_delay_ms: 0,
    }
}

pub fn a_output(constraints: &[(&str, &str, &str)]) -> String {
    let items: Vec<Value> = constraints
        .iter()
        .map(|(t, d, e)| {
            serde_json::json!({
                "constraint_type": t,
                "description": d,
                "evidence": e
            })
        })
        .collect();
    serde_json::json!({ "constraints": items }).to_string()
}

pub fn b_output(passed: bool, violations: Vec<Value>, approved: &[String]) -> String {
    serde_json::json!({
        "validation_passed": passed,
        "violations": violations,
        "approved_approach": {
            "entity_list": approved,
            "notes": ["approved for implementation"]
        }
    })
    .to_string()
}

pub fn node_json(
    id: u32,
    name: &str,
    qualified: &str,
    file: &str,
    desc: &str,
    covering: Vec<String>,
) -> Value {
    serde_json::json!({
        "node_id": id,
        "entity_name": name,
        "qualified_name": qualified,
        "file_path": file,
        "change_type": "Fix",
        "change_description": desc,
        "covering_tests": covering,
        "estimated_complexity_score": 2,
        "community_id": 0,
        "is_database_entity": false,
        "is_test_entity": false,
        "must_edit": true
    })
}

pub fn valid_plan_json(alpha: &str, beta: &str, greet: &str, alpha_test: &str) -> String {
    fn simple(q: &str) -> &str {
        q.rsplit("::").next().unwrap_or(q)
    }
    let mut greet_node = node_json(
        2,
        simple(greet),
        greet,
        "src/lib.rs",
        "Update the greet call site to match the new alpha behavior carefully.",
        vec![],
    );
    greet_node["community_id"] = serde_json::json!(1);
    serde_json::json!({
        "complexity": "Simple",
        "token_budget": 15000,
        "nodes": [
            node_json(
                0,
                simple(alpha),
                alpha,
                "src/lib.rs",
                "Tune alpha behavior for the requested change carefully now.",
                vec![alpha_test.to_string()],
            ),
            node_json(
                1,
                simple(beta),
                beta,
                "src/lib.rs",
                "Update the beta call site to match the new alpha behavior carefully.",
                vec![],
            ),
            greet_node,
        ],
        "edges": [
            {"from_node": 1, "to_node": 0, "edge_type": "DependsOn", "reason": "beta calls alpha, so alpha must be edited first"},
            {"from_node": 2, "to_node": 0, "edge_type": "DependsOn", "reason": "greet calls alpha, so alpha must be edited first"},
        ],
        "parallel_groups": [[0], [1, 2]],
        "topological_order": [0, 1, 2],
        "multi_agent_viable": true,
        "estimated_turns": 2
    })
    .to_string()
}

pub fn orient_text(targets: &[&str], tests: &[&str], complexity: &str) -> String {
    format!(
        "Analysis complete.\n\n{}",
        super::tool_fixture::fenced_plan(targets, tests, complexity)
    )
}
