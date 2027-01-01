//! Shared SIM test doubles (sub-phase 4.1): a canned-result
//! `FakeCheck`, runner construction helpers, an in-memory tracer,
//! and a minimal owned `SIMContext` fixture.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};

use agent_core::trace::{LogEntry, Tracer};
use agent_core::types::{
    BudgetState, BudgetTracker, ChangeType, NodeId, Phase, SessionId, TDGNode, TaskComplexity,
    TaskPlan, TaskPlanFull, TestRunResult,
};
use knowledge::readcache::ReadCache;
use serde_json::{json, Value};
use session::ollama::llm::ChatMessage;
use session::pha::sim::pevg::PevgEstimate;
use session::pha::sim::stub::STUB_NAMES;
use session::pha::sim::types::{
    CheckResult, FailureLayer, PreflightRepeat, SIMCheck, SIMContext, ToolCallRecord, TraceRecent,
};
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
    let runner = SIMRunner::with_checks(
        checks,
        tracer,
        budget_ms,
        3,
        session::pha::sim::pevg::PevgConfig::default(),
        session::pha::sim::TeccsConfig::default(),
        session::pha::sim::RetryPolicy::default(),
        session::pha::sim::PlanAnchorConfig::default(),
        session::pha::sim::MlldConfig::default(),
        session::pha::sim::PreflightConfig::default(),
    )
    .unwrap();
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

/// Pass check that records the PEVG score visible in its ctx
/// (outer `None` until called; inner is `last_pevg_result`'s
/// score). Used to prove the runner's Layer-2 → 3–7 rebind (T14).
pub struct CaptureCheck {
    pub layer: u8,
    pub seen: Arc<Mutex<Option<Option<f32>>>>,
}

impl CaptureCheck {
    pub fn new(layer: u8, seen: Arc<Mutex<Option<Option<f32>>>>) -> Self {
        Self { layer, seen }
    }
}

impl SIMCheck for CaptureCheck {
    fn check(&self, ctx: &SIMContext<'_>) -> CheckResult {
        *self.seen.lock().unwrap() = Some(ctx.last_pevg_result.as_ref().map(|p| p.score));
        CheckResult::Pass
    }

    fn layer_number(&self) -> u8 {
        self.layer
    }

    fn name(&self) -> &str {
        "Capture"
    }
}

fn base_row(action_type: &str, turn: u32) -> TraceRecent {
    TraceRecent {
        action_type: action_type.to_string(),
        phase: "EXECUTE".to_string(),
        tool_name: None,
        turn,
        success: None,
        output: None,
        tool_input: None,
        sim_check: None,
        sim_verdict: None,
    }
}

/// Generic trace row (e.g. `NODE_COMPLETION_DETECTED`).
pub fn plain_row(action_type: &str, turn: u32) -> TraceRecent {
    base_row(action_type, turn)
}

/// `TOOL_RESULT` row for `tool` with the given success flag.
pub fn tool_result(tool: &str, turn: u32, success: bool) -> TraceRecent {
    let mut row = base_row("TOOL_RESULT", turn);
    row.tool_name = Some(tool.to_string());
    row.success = Some(success);
    row
}

/// `edit_file` result row carrying the JSON input the signal
/// extractor reads (`path`/`old_text`/`new_text`).
pub fn edit_result(
    turn: u32,
    path: &str,
    success: bool,
    old_text: &str,
    new_text: &str,
) -> TraceRecent {
    let mut row = tool_result("edit_file", turn, success);
    row.tool_input =
        Some(json!({"path": path, "old_text": old_text, "new_text": new_text}).to_string());
    row
}

/// `run_tests` result row whose output preview carries counts.
pub fn run_tests_result(turn: u32, pass: u32, fail: u32) -> TraceRecent {
    let mut row = tool_result("run_tests", turn, fail == 0);
    row.output = Some(json!({"pass_count": pass, "fail_count": fail}).to_string());
    row
}

/// `SIM_CHECK` row as written for a non-Pass layer outcome.
pub fn sim_check_row(check: &str, verdict: &str, turn: u32) -> TraceRecent {
    let mut row = base_row("SIM_CHECK", turn);
    row.sim_check = Some(check.to_string());
    row.sim_verdict = Some(verdict.to_string());
    row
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
    pub edited_files: Vec<String>,
    pub streak: u32,
    pub last_pevg: Option<PevgEstimate>,
    pub last_response: Option<String>,
    pub second_pevg: Option<f32>,
    pub last_attribution: Option<FailureLayer>,
    pub node_ever_passed: Vec<bool>,
    pub turns_passing: u8,
    pub current_tier: u8,
    pub retry_this_node: u8,
    pub retry_this_session: u8,
    pub drift_turns: u8,
    pub loop_window: Vec<ToolCallRecord>,
    pub loop_turns: u8,
    pub teccs_requested: bool,
    pub embedding_cache: HashMap<String, Vec<f32>>,
    pub preflight_repeat: Option<PreflightRepeat>,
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
            edited_files: Vec::new(),
            streak: 0,
            last_pevg: None,
            last_response: None,
            second_pevg: None,
            last_attribution: None,
            node_ever_passed: Vec::new(),
            turns_passing: 0,
            current_tier: session::pha::sim::retry::NORMAL_EXECUTE_TIER,
            retry_this_node: 0,
            retry_this_session: 0,
            drift_turns: 0,
            loop_window: Vec::new(),
            loop_turns: 0,
            teccs_requested: false,
            embedding_cache: HashMap::new(),
            preflight_repeat: None,
        }
    }

    /// Append a node (file + qualified name) and rebuild the
    /// topological order so `current_node_index == 0` resolves to
    /// the first node added.
    pub fn with_node(&mut self, file_path: &str, qualified_name: &str) {
        let id = NodeId(self.full.nodes.len() as u32);
        self.full.nodes.push(TDGNode {
            node_id: id,
            entity_name: qualified_name
                .rsplit("::")
                .next()
                .unwrap_or(qualified_name)
                .to_string(),
            qualified_name: qualified_name.to_string(),
            file_path: PathBuf::from(file_path),
            change_type: ChangeType::Fix,
            change_description: String::new(),
            covering_tests: Vec::new(),
            constraints: Vec::new(),
            community_id: 0,
            estimated_complexity_score: 0,
            is_database_entity: false,
            is_test_entity: false,
            is_derived_entity: false,
            must_edit: false,
            done: false,
            line_start: None,
            line_end: None,
            language: None,
            body_hash: None,
            is_public: false,
            knowledge_graph_missing: false,
        });
        self.full.topological_order = self.full.nodes.iter().map(|n| n.node_id).collect();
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
            last_model_response: self.last_response.as_deref(),
            budget_tracker: &self.budget,
            last_test_results: &self.test_results,
            readcache: &self.readcache,
            action_trace_recent: &self.recent,
            last_checkpoint_turn: 0,
            checkpoint_interval: 3,
            orient_task_plan: &self.orient,
            last_pevg_result: self.last_pevg.clone(),
            consecutive_no_progress_turns: self.streak,
            session_edited_files: &self.edited_files,
            second_to_last_pevg_score: self.second_pevg,
            last_attribution: self.last_attribution,
            node_ever_had_all_tests_pass: &self.node_ever_passed,
            turns_on_node_with_tests_passing: self.turns_passing,
            current_tier: self.current_tier,
            retry_count_this_node: self.retry_this_node,
            retry_count_this_session: self.retry_this_session,
            drift_consecutive_turns: self.drift_turns,
            loop_window: &self.loop_window,
            consecutive_loop_turns: self.loop_turns,
            teccs_trigger_requested: self.teccs_requested,
            embedding_cache: &self.embedding_cache,
            preflight_repeat: self.preflight_repeat.clone(),
        }
    }
}

/// Build a window record the way the context builder would: real
/// evidence-style hashes via canonical JSON (4.6 tests).
pub fn loop_record(
    tool_name: &str,
    turn: u32,
    input: Value,
    result: Option<Value>,
) -> ToolCallRecord {
    let input_text = agent_core::trace::canonical_json(&input);
    let path_of = |v: &Value| {
        ["path", "file_path"]
            .iter()
            .find_map(|k| v.get(*k).and_then(|s| s.as_str()))
            .map(|p| p.replace('\\', "/"))
    };
    let entity_name = ["name", "entity", "qualified_name"]
        .iter()
        .find_map(|k| input.get(*k).and_then(|s| s.as_str()))
        .map(str::to_string);
    let query = input
        .get("query")
        .and_then(|s| s.as_str())
        .map(str::to_string);
    let content_hash = ["new_text", "new_content"]
        .iter()
        .find_map(|k| input.get(*k).and_then(|s| s.as_str()))
        .map(|t| agent_core::trace::sha256_hex(t.as_bytes()));
    let targets = input
        .get("targets")
        .and_then(|t| t.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    let fail_set = result
        .as_ref()
        .and_then(|r| {
            r.get("result")
                .and_then(|x| x.get("results"))
                .or_else(|| r.get("results"))
        })
        .and_then(|r| r.as_array())
        .map(|arr| {
            arr.iter()
                .filter(|x| x.get("status").and_then(|s| s.as_str()) == Some("failed"))
                .filter_map(|x| x.get("name").and_then(|n| n.as_str()))
                .map(str::to_string)
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    ToolCallRecord {
        tool_name: tool_name.to_string(),
        turn_number: turn,
        arguments_hash: agent_core::trace::sha256_hex(input_text.as_bytes()),
        result_hash: result.as_ref().map(|r| {
            agent_core::trace::sha256_hex(agent_core::trace::canonical_json(r).as_bytes())
        }),
        input_preview: input_text.chars().take(200).collect(),
        path: path_of(&input),
        content_hash,
        entity_name,
        include_body: input
            .get("include_body")
            .and_then(|v| v.as_bool())
            .unwrap_or(false),
        query,
        targets,
        fail_set,
    }
}
