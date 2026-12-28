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
    let fx = fixture(tag, true, &INDEXED_FILES);
    let conn = db::open(&fx.db_path).unwrap();
    let mut config = test_config();
    if let Some(max) = orient_max {
        config.phases.orient_max_turns = max;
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
