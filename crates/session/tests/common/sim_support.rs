//! Shared SIM test doubles (sub-phase 4.1): a canned-result
//! `FakeCheck`, runner construction helpers, an in-memory tracer,
//! and a minimal owned `SIMContext` fixture.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc;
use std::sync::Arc;

use agent_core::trace::{LogEntry, Tracer};
use agent_core::types::{
    BudgetState, BudgetTracker, NodeId, Phase, SessionId, TaskComplexity, TaskPlan, TaskPlanFull,
    TestRunResult,
};
use knowledge::readcache::ReadCache;
use serde_json::Value;
use session::ollama::llm::ChatMessage;
use session::pha::sim::stub::STUB_NAMES;
use session::pha::sim::types::{CheckResult, SIMCheck, SIMContext, TraceRecent};
use session::pha::sim::SIMRunner;

pub struct FakeCheck {
    pub layer: u8,
    pub name: String,
    pub result: CheckResult,
    pub applicable: bool,
    pub calls: Arc<AtomicUsize>,
    pub sleep_ms: u64,
    pub once: bool,
    pub fired: Arc<AtomicBool>,
}

impl SIMCheck for FakeCheck {
    fn check(&self, _ctx: &SIMContext<'_>) -> CheckResult {
        self.calls.fetch_add(1, Ordering::SeqCst);
        if self.sleep_ms > 0 {
            std::thread::sleep(std::time::Duration::from_millis(self.sleep_ms));
        }
        if self.once && self.fired.swap(true, Ordering::SeqCst) {
            return CheckResult::Pass;
        }
        self.result.clone()
    }

    fn layer_number(&self) -> u8 {
        self.layer
    }

    fn name(&self) -> &str {
        &self.name
    }

    fn is_applicable(&self, _ctx: &SIMContext<'_>) -> bool {
        self.applicable
    }
}

#[derive(Clone)]
pub struct FakeSpec {
    pub result: CheckResult,
    pub applicable: bool,
    pub sleep_ms: u64,
    pub once: bool,
}

pub fn spec(result: CheckResult) -> FakeSpec {
    FakeSpec {
        result,
        applicable: true,
        sleep_ms: 0,
        once: false,
    }
}

pub fn pass_specs() -> Vec<FakeSpec> {
    (0..7).map(|_| spec(CheckResult::Pass)).collect()
}

/// Build a validated 7-layer runner from specs; returns per-layer
/// `check()` call counters alongside.
pub fn make_runner(
    tracer: Arc<Tracer>,
    budget_ms: u32,
    specs: Vec<FakeSpec>,
) -> (SIMRunner, Vec<Arc<AtomicUsize>>) {
    assert_eq!(specs.len(), 7);
    let mut calls = Vec::new();
    let mut checks: Vec<Box<dyn SIMCheck>> = Vec::new();
    for (i, s) in specs.into_iter().enumerate() {
        let counter = Arc::new(AtomicUsize::new(0));
        calls.push(counter.clone());
        checks.push(Box::new(FakeCheck {
            layer: (i + 1) as u8,
            name: STUB_NAMES[i].to_string(),
            result: s.result,
            applicable: s.applicable,
            calls: counter,
            sleep_ms: s.sleep_ms,
            once: s.once,
            fired: Arc::new(AtomicBool::new(false)),
        }));
    }
    let runner = SIMRunner::with_checks(checks, tracer, budget_ms, 3).unwrap();
    (runner, calls)
}

pub fn mem_tracer(log_tx: Option<mpsc::Sender<LogEntry>>) -> Arc<Tracer> {
    Arc::new(Tracer::in_memory(SessionId::new(), log_tx, None).unwrap())
}

pub fn drain_logs(rx: &mpsc::Receiver<LogEntry>) -> Vec<LogEntry> {
    let mut out = Vec::new();
    while let Ok(entry) = rx.try_recv() {
        out.push(entry);
    }
    out
}

fn dummy_orient_plan(session: SessionId) -> TaskPlan {
    TaskPlan {
        plan_id: uuid::Uuid::new_v4(),
        session_id: session,
        created_at: chrono::Utc::now(),
        raw_task: "sim test task".to_string(),
        target_entities: Vec::new(),
        dependency_entities: Vec::new(),
        test_entities: Vec::new(),
        risk_flags: Vec::new(),
        estimated_complexity: TaskComplexity::Simple,
        has_database_changes: false,
        has_concurrent_code: false,
        has_ui_changes: false,
        ambiguities: Vec::new(),
        extraction_strategy: Default::default(),
    }
}

/// Owned backing store for one `SIMContext` (all-empty plans/history).
pub struct CtxFixture {
    pub full: TaskPlanFull,
    pub orient: TaskPlan,
    pub completed: HashSet<NodeId>,
    pub history: Vec<ChatMessage>,
    pub tool_calls: Vec<(String, Value, bool)>,
    pub budget: BudgetTracker,
    pub test_results: HashMap<NodeId, TestRunResult>,
    pub readcache: Arc<ReadCache>,
    pub recent: Vec<TraceRecent>,
}

impl CtxFixture {
    pub fn new() -> Self {
        let session = SessionId::new();
        let orient = dummy_orient_plan(session);
        let full = TaskPlanFull {
            task_plan: orient.clone(),
            nodes: Vec::new(),
            edges: Vec::new(),
            parallel_groups: Vec::new(),
            critical_path: Vec::new(),
            topological_order: Vec::new(),
            multi_agent_viable: false,
            complexity: TaskComplexity::Simple,
            token_budget: 15_000,
            cyclic_groups: Vec::new(),
            community_span: 0,
            knowledge_graph_missing_nodes: Vec::new(),
            constraint_document: None,
            validation_result: None,
            plan_quality_score: 0.0,
            estimated_turns: 0,
        };
        let conn = agent_core::db::open_in_memory().unwrap();
        let readcache = Arc::new(
            ReadCache::new(&conn, "sim-test-session", std::env::temp_dir().as_path()).unwrap(),
        );
        Self {
            full,
            orient,
            completed: HashSet::new(),
            history: vec![ChatMessage::user("do the thing")],
            tool_calls: Vec::new(),
            budget: BudgetTracker {
                task_budget: 15_000,
                tokens_used: 100,
                current_state: BudgetState::Nominal,
                state_history: Vec::new(),
                circuit_breaker: Default::default(),
            },
            test_results: HashMap::new(),
            readcache,
            recent: Vec::new(),
        }
    }

    pub fn ctx(&self) -> SIMContext<'_> {
        SIMContext {
            session_id: "sim-test-session",
            current_phase: Phase::Execute,
            turn_number: 3,
            total_turns: 3,
            task_plan: &self.full,
            current_node_index: 0,
            completed_node_ids: &self.completed,
            conversation_history: &self.history,
            last_tool_calls: &self.tool_calls,
            last_model_response: None,
            budget_tracker: &self.budget,
            last_test_results: &self.test_results,
            readcache: &self.readcache,
            action_trace_recent: &self.recent,
            last_checkpoint_turn: 0,
            checkpoint_interval: 3,
            orient_task_plan: &self.orient,
        }
    }
}
