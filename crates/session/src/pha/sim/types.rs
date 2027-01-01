//! SIM pipeline types (Phase 4.1): per-check results, the aggregate run
//! verdict, context modifications a `Warn` can request, and the full
//! context handed to every check on each EXECUTE turn.
//!
//! The guide's aggregate type is named [`SimRunVerdict`] here because
//! agent-core already owns a per-check `SimVerdict` simple enum used by
//! the trace layer. One guide adaptation: [`SIMAction::ContextTrimmed`]
//! carries the trim count so it maps cleanly to
//! [`ContextModification::TrimHistory`].

use std::collections::{HashMap, HashSet};

use agent_core::types::ids::NodeId;
use agent_core::types::planning::{TaskPlan, TaskPlanFull, TestRunResult};
use agent_core::types::primitives::Phase;
use agent_core::types::session::BudgetTracker;
use knowledge::readcache::ReadCache;

use crate::ollama::llm::types::ChatMessage;

use super::anchor_text::DriftSeverity;
use super::pevg::PevgEstimate;

/// Why a layer did not execute its check this turn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkipReason {
    /// The `sim_budget_ms` budget was exhausted before this layer ran.
    BudgetExceeded,
    /// The check reported `is_applicable() == false`.
    NotApplicable,
    /// An earlier layer returned `Block` (hard short-circuit).
    HardShortCircuit,
}

impl SkipReason {
    pub fn as_str(&self) -> &'static str {
        match self {
            SkipReason::BudgetExceeded => "SKIPPED_BUDGET",
            SkipReason::NotApplicable => "SKIPPED_NA",
            SkipReason::HardShortCircuit => "SKIPPED_HARD",
        }
    }
}

/// What a check did when it returned `Warn` (recorded in the trace).
#[derive(Debug, Clone, PartialEq)]
pub enum SIMAction {
    /// Full plan-anchor text built by Layer 3 (4.5); the loop
    /// prepends it to the EXECUTE task context.
    InjectedPlanAnchor(String),
    InjectedCorrectionHint(String),
    SavedCheckpoint,
    /// History trimmed by this many messages (guide adaptation: the count
    /// travels with the action so the loop can apply the trim).
    ContextTrimmed(u32),
    /// Escalate the model tier for the upcoming EXECUTE call (4.4
    /// retry rule; LAYER_2 capability failure with budget left).
    EscalateModelTier {
        from_tier: u8,
        to_tier: u8,
    },
    None,
}

impl SIMAction {
    pub fn as_str(&self) -> Option<String> {
        match self {
            SIMAction::InjectedPlanAnchor(_) => Some("INJECTED_PLAN_ANCHOR".into()),
            SIMAction::InjectedCorrectionHint(_) => Some("INJECTED_CORRECTION_HINT".into()),
            SIMAction::SavedCheckpoint => Some("SAVED_CHECKPOINT".into()),
            SIMAction::ContextTrimmed(n) => Some(format!("CONTEXT_TRIMMED({n})")),
            SIMAction::EscalateModelTier { .. } => Some("ESCALATE_MODEL_TIER".into()),
            SIMAction::None => None,
        }
    }
}

/// Which TECCS trigger fired a checkpoint (4.3).
#[derive(Debug, Clone, PartialEq)]
pub enum CheckpointTrigger {
    /// Previous-turn PEVG spiked (score jumped ≥ 0.2 past threshold).
    PevgSpike { from: f32, to: f32 },
    /// First time all covering tests pass for the current node.
    AllTestsPass { node_name: String, pass_count: u32 },
    /// Interval since the last checkpoint reached.
    IntervalReached { turns_since_last: u8 },
    /// Upcoming turn looks risky (keywords / LAYER_3 last turn).
    PreRiskyAction { risk_description: String },
    /// One-shot checkpoint requested by Layer 4's edit-revert
    /// oscillation detection (4.6); consumed by TECCS next turn.
    RequestedByLayer4,
}

impl CheckpointTrigger {
    /// Stable label for trace payloads / TUI formatting.
    pub fn as_str(&self) -> &'static str {
        match self {
            CheckpointTrigger::PevgSpike { .. } => "PEVG_SPIKE",
            CheckpointTrigger::AllTestsPass { .. } => "ALL_TESTS_PASS",
            CheckpointTrigger::IntervalReached { .. } => "INTERVAL_REACHED",
            CheckpointTrigger::PreRiskyAction { .. } => "PRE_RISKY_ACTION",
            CheckpointTrigger::RequestedByLayer4 => "LAYER4_REQUESTED",
        }
    }
}

/// Hint injected when the frozen-solution detector fires (4.3):
/// covering tests pass but the agent keeps iterating.
pub const FROZEN_SOLUTION_HINT: &str = "All covering tests for this node pass. Consider calling task_complete or advancing to the next TDG node.";

/// One layer's verdict for this turn.
#[derive(Debug, Clone, PartialEq)]
pub enum CheckResult {
    Pass,
    Warn {
        message: String,
        action_taken: SIMAction,
    },
    Block {
        reason: String,
        instruction: Option<String>,
    },
    Checkpoint {
        description: String,
        trigger: CheckpointTrigger,
        frozen_solution_detected: bool,
    },
    Skipped {
        reason: SkipReason,
    },
}

impl CheckResult {
    /// Stable string for trace rows / payloads (matches agent-core
    /// `SimVerdict` display for the four executed verdicts).
    pub fn verdict_str(&self) -> &'static str {
        match self {
            CheckResult::Pass => "PASS",
            CheckResult::Warn { .. } => "WARN",
            CheckResult::Block { .. } => "BLOCK",
            CheckResult::Checkpoint { .. } => "CHECKPOINT",
            CheckResult::Skipped { reason } => reason.as_str(),
        }
    }

    /// Human-readable detail carried into the per-layer trace evidence.
    pub fn message(&self) -> Option<&str> {
        match self {
            CheckResult::Pass => None,
            CheckResult::Warn { message, .. } => Some(message.as_str()),
            CheckResult::Block { reason, .. } => Some(reason.as_str()),
            CheckResult::Checkpoint { description, .. } => Some(description.as_str()),
            CheckResult::Skipped { .. } => None,
        }
    }

    pub fn action(&self) -> Option<&SIMAction> {
        match self {
            CheckResult::Warn { action_taken, .. } => Some(action_taken),
            _ => None,
        }
    }
}

/// A change to the upcoming assembly the loop must apply (from `Warn`).
#[derive(Debug, Clone, PartialEq)]
pub enum ContextModification {
    /// Prepend this plan-anchor text to the EXECUTE task context (4.5).
    InjectPlanAnchor(String),
    InjectCorrectionHint(String),
    SetIsNodeFirstTurn(bool),
    TrimHistory(usize),
    ForceNodeContext(NodeId),
    /// Use this model tier (1..=3) for the upcoming EXECUTE call
    /// instead of the normal routing (4.4 retry-rule escalation).
    EscalateModelTier(u8),
}

/// Aggregate outcome of one SIM run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SimOutcome {
    Proceed,
    ProceedWithModification,
    BlockThisTurn,
    Checkpoint,
}

impl SimOutcome {
    pub fn as_str(&self) -> &'static str {
        match self {
            SimOutcome::Proceed => "Proceed",
            SimOutcome::ProceedWithModification => "ProceedWithModification",
            SimOutcome::BlockThisTurn => "BlockThisTurn",
            SimOutcome::Checkpoint => "Checkpoint",
        }
    }
}

/// FLAE failure attribution (4.2): which layer owns the latest failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailureLayer {
    /// Specification: the task was misunderstood or misspecified.
    Layer1,
    /// Capability: correct context, wrong model output.
    Layer2,
    /// Context: the model lost track of the plan or current node.
    Layer3,
    /// Execution: tool infrastructure / environment failure.
    Layer4,
}

impl FailureLayer {
    pub fn as_str(&self) -> &'static str {
        match self {
            FailureLayer::Layer1 => "LAYER_1",
            FailureLayer::Layer2 => "LAYER_2",
            FailureLayer::Layer3 => "LAYER_3",
            FailureLayer::Layer4 => "LAYER_4",
        }
    }

    pub fn from_label(s: &str) -> Option<Self> {
        match s {
            "LAYER_1" => Some(FailureLayer::Layer1),
            "LAYER_2" => Some(FailureLayer::Layer2),
            "LAYER_3" => Some(FailureLayer::Layer3),
            "LAYER_4" => Some(FailureLayer::Layer4),
            _ => None,
        }
    }
}

/// Everything one `SIMRunner::run` produced for a turn.
#[derive(Debug, Clone)]
pub struct SimRunVerdict {
    pub layer_results: [CheckResult; 7],
    pub overall: SimOutcome,
    pub context_modifications: Vec<ContextModification>,
    pub total_duration_ms: u64,
    pub budget_exceeded: bool,
    /// Turn PEVG estimate from the Layer-2 sidecar (4.2), if produced.
    pub pevg: Option<PevgEstimate>,
    /// Failure attribution from the Layer-2 sidecar (4.2), if any.
    pub attribution: Option<FailureLayer>,
    /// Loop-detection signal from the Layer-4 sidecar (4.6), if any
    /// loop pattern fired this turn (even at Pass-level severity).
    pub loop_signal: Option<LoopSignal>,
}

/// Layer-4 loop-detection signal (4.6 sidecar): the aggregate base
/// severity before PEVG/consecutive suppression mapping, plus the
/// Pattern-2 (edit-revert) marker the loop uses to arm TECCS.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LoopSignal {
    pub severity: DriftSeverity,
    pub edit_revert: bool,
}

impl SimRunVerdict {
    /// The `Block` instruction to inject as a user message, if any layer
    /// blocked with one.
    pub fn blocked_instruction(&self) -> Option<&str> {
        self.layer_results.iter().find_map(|r| match r {
            CheckResult::Block { instruction, .. } => instruction.as_deref(),
            _ => None,
        })
    }
}

/// One row of the recent-action-trace prefetch (last 20 trace rows),
/// reduced to the fields checks need.
#[derive(Debug, Clone)]
pub struct TraceRecent {
    pub action_type: String,
    pub phase: String,
    pub tool_name: Option<String>,
    pub turn: u32,
    pub success: Option<bool>,
    /// Tool output preview (≤500 chars) for TOOL_RESULT rows (4.2:
    /// PEVG/FLAE scan this for test counts and environment errors).
    pub output: Option<String>,
    /// Raw tool_input JSON for TOOL_CALL/TOOL_RESULT rows (4.2:
    /// edit paths and exact-repeat detection).
    pub tool_input: Option<String>,
    /// SIM layer name for SIM_CHECK rows (4.2 signal extraction).
    pub sim_check: Option<String>,
    /// SIM verdict string for SIM_CHECK rows.
    pub sim_verdict: Option<String>,
}

/// One EXECUTE tool call from the Layer-4 detection window (4.6):
/// hashes come from the trace rows' `evidence_hash` (canonical-JSON
/// SHA-256 of parameters / result envelope); the remaining fields are
/// parsed from the stored input/output by the context builder.
#[derive(Debug, Clone, Default)]
pub struct ToolCallRecord {
    pub tool_name: String,
    pub turn_number: u32,
    /// SHA-256 of canonical arguments JSON (TOOL_CALL evidence hash).
    pub arguments_hash: String,
    /// SHA-256 of the result envelope (TOOL_RESULT evidence hash).
    pub result_hash: Option<String>,
    /// First 200 chars of tool_input, for hints/messages.
    pub input_preview: String,
    /// Normalized (`/`-separated) edit/get_file target path.
    pub path: Option<String>,
    /// SHA-256 of an edit's `new_text` (Pattern-2 content identity).
    pub content_hash: Option<String>,
    /// `get_entity` name argument, as passed.
    pub entity_name: Option<String>,
    pub include_body: bool,
    /// `search_code` query argument.
    pub query: Option<String>,
    /// `run_tests` targets.
    pub targets: Vec<String>,
    /// Failed test names from a `run_tests` result (Pattern 1).
    pub fail_set: Vec<String>,
}

/// Everything a SIM check may inspect, assembled fresh each EXECUTE turn.
/// All fields are borrows of loop/state-owned data (the budget tracker is
/// a snapshot clone taken by the builder).
pub struct SIMContext<'a> {
    pub session_id: &'a str,
    pub current_phase: Phase,
    pub turn_number: u32,
    pub total_turns: u32,
    pub task_plan: &'a TaskPlanFull,
    pub current_node_index: usize,
    pub completed_node_ids: &'a HashSet<NodeId>,
    pub conversation_history: &'a [ChatMessage],
    /// `(tool_name, input_json, success)` for recent tool calls.
    pub last_tool_calls: &'a [(String, serde_json::Value, bool)],
    pub last_model_response: Option<&'a str>,
    pub budget_tracker: &'a BudgetTracker,
    pub last_test_results: &'a HashMap<NodeId, TestRunResult>,
    pub readcache: &'a ReadCache,
    pub action_trace_recent: &'a [TraceRecent],
    pub last_checkpoint_turn: u32,
    pub checkpoint_interval: u8,
    pub orient_task_plan: &'a TaskPlan,
    /// Previous turn's PEVG estimate (4.2; restored partial after
    /// resume, full within a live session). The runner replaces this
    /// with the current turn's estimate before layers 3–7 run.
    pub last_pevg_result: Option<PevgEstimate>,
    /// Consecutive turns with zero forward signals entering this turn
    /// (4.2 PEVG budget-drag + FLAE Layer-1 streak).
    pub consecutive_no_progress_turns: u32,
    /// Files successfully edited/created this session (4.2:
    /// new-vs-re-edit signal discrimination).
    pub session_edited_files: &'a [String],
    /// PEVG score from two turns ago (4.3 TECCS spike baseline).
    pub second_to_last_pevg_score: Option<f32>,
    /// Previous turn's FLAE attribution (4.3 TECCS pre-risky
    /// signal; Layers 1–2 read the previous turn's value).
    pub last_attribution: Option<FailureLayer>,
    /// Per-node ever-all-tests-passed flags entering this turn
    /// (4.3 Trigger 2 first-pass detection).
    pub node_ever_had_all_tests_pass: &'a [bool],
    /// Consecutive turns entering this turn with all covering
    /// tests passing on the current node (4.3 frozen detector).
    pub turns_on_node_with_tests_passing: u8,
    /// Effective EXECUTE model tier for this turn (4.4): the pending
    /// escalation tier if one is active, else the normal tier (2).
    pub current_tier: u8,
    /// Escalations already used on the current node (4.4 retry rule).
    pub retry_count_this_node: u8,
    /// Escalations already used across the session (4.4 retry rule).
    pub retry_count_this_session: u8,
    /// Consecutive drift turns entering this turn (4.5 Plan Anchor;
    /// the loop persists the check's effective count post-verdict).
    pub drift_consecutive_turns: u8,
    /// EXECUTE tool calls over the loop-detection window (4.6),
    /// chronological; built by the context builder from the trace.
    pub loop_window: &'a [ToolCallRecord],
    /// Consecutive turns with any loop signal entering this turn
    /// (4.6; loop-persisted from the sidecar).
    pub consecutive_loop_turns: u8,
    /// One-shot TECCS checkpoint request armed by Layer 4's
    /// edit-revert detection last turn (4.6).
    pub teccs_trigger_requested: bool,
    /// Search-query embedding cache (4.6; loop-owned, read-only here).
    pub embedding_cache: &'a HashMap<String, Vec<f32>>,
    /// Repeated pre-flight failure snapshot entering this turn
    /// (4.7 Layer 5 retrospective; Some when the same file has
    /// been blocked ≥2 times with the same error type since its
    /// last successful edit).
    pub preflight_repeat: Option<PreflightRepeat>,
}

/// Layer-5 retrospective snapshot (4.7): one (file, error type)
/// pair blocked repeatedly since the file's last applied edit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreflightRepeat {
    pub path: String,
    pub error_type: String,
    pub count: u8,
    pub detail: String,
}

impl<'a> SIMContext<'a> {
    /// Copy with a replaced `last_pevg_result` (4.2 runner rebind
    /// after Layer 2). Every other field is a ref/scalar and carries
    /// over unchanged.
    pub fn with_last_pevg(&self, pevg: Option<PevgEstimate>) -> SIMContext<'a> {
        SIMContext {
            session_id: self.session_id,
            current_phase: self.current_phase,
            turn_number: self.turn_number,
            total_turns: self.total_turns,
            task_plan: self.task_plan,
            current_node_index: self.current_node_index,
            completed_node_ids: self.completed_node_ids,
            conversation_history: self.conversation_history,
            last_tool_calls: self.last_tool_calls,
            last_model_response: self.last_model_response,
            budget_tracker: self.budget_tracker,
            last_test_results: self.last_test_results,
            readcache: self.readcache,
            action_trace_recent: self.action_trace_recent,
            last_checkpoint_turn: self.last_checkpoint_turn,
            checkpoint_interval: self.checkpoint_interval,
            orient_task_plan: self.orient_task_plan,
            last_pevg_result: pevg,
            consecutive_no_progress_turns: self.consecutive_no_progress_turns,
            session_edited_files: self.session_edited_files,
            second_to_last_pevg_score: self.second_to_last_pevg_score,
            last_attribution: self.last_attribution,
            node_ever_had_all_tests_pass: self.node_ever_had_all_tests_pass,
            turns_on_node_with_tests_passing: self.turns_on_node_with_tests_passing,
            current_tier: self.current_tier,
            retry_count_this_node: self.retry_count_this_node,
            retry_count_this_session: self.retry_count_this_session,
            drift_consecutive_turns: self.drift_consecutive_turns,
            loop_window: self.loop_window,
            consecutive_loop_turns: self.consecutive_loop_turns,
            teccs_trigger_requested: self.teccs_trigger_requested,
            embedding_cache: self.embedding_cache,
            preflight_repeat: self.preflight_repeat.clone(),
        }
    }

    /// Copy with a replaced `last_attribution` (4.4 runner rebind
    /// after Layer 2, so Layers 3–7 see this turn's classification).
    pub fn with_last_attribution(&self, attribution: Option<FailureLayer>) -> SIMContext<'a> {
        self.with_attribution_only(attribution)
    }

    fn with_attribution_only(&self, attribution: Option<FailureLayer>) -> SIMContext<'a> {
        SIMContext {
            session_id: self.session_id,
            current_phase: self.current_phase,
            turn_number: self.turn_number,
            total_turns: self.total_turns,
            task_plan: self.task_plan,
            current_node_index: self.current_node_index,
            completed_node_ids: self.completed_node_ids,
            conversation_history: self.conversation_history,
            last_tool_calls: self.last_tool_calls,
            last_model_response: self.last_model_response,
            budget_tracker: self.budget_tracker,
            last_test_results: self.last_test_results,
            readcache: self.readcache,
            action_trace_recent: self.action_trace_recent,
            last_checkpoint_turn: self.last_checkpoint_turn,
            checkpoint_interval: self.checkpoint_interval,
            orient_task_plan: self.orient_task_plan,
            last_pevg_result: self.last_pevg_result.clone(),
            consecutive_no_progress_turns: self.consecutive_no_progress_turns,
            session_edited_files: self.session_edited_files,
            second_to_last_pevg_score: self.second_to_last_pevg_score,
            last_attribution: attribution,
            node_ever_had_all_tests_pass: self.node_ever_had_all_tests_pass,
            turns_on_node_with_tests_passing: self.turns_on_node_with_tests_passing,
            current_tier: self.current_tier,
            retry_count_this_node: self.retry_count_this_node,
            retry_count_this_session: self.retry_count_this_session,
            drift_consecutive_turns: self.drift_consecutive_turns,
            loop_window: self.loop_window,
            consecutive_loop_turns: self.consecutive_loop_turns,
            teccs_trigger_requested: self.teccs_trigger_requested,
            embedding_cache: self.embedding_cache,
            preflight_repeat: self.preflight_repeat.clone(),
        }
    }
}

/// Sidecar returned alongside a [`CheckResult`] (4.2): the PEVG
/// estimate and FLAE attribution produced by Layer 2, consumed by
/// the runner (aggregation, ctx rebind for layers 3–7, TUI update).
#[derive(Debug, Clone, PartialEq)]
pub struct CheckOutcome {
    pub result: CheckResult,
    pub pevg: Option<PevgEstimate>,
    pub attribution: Option<FailureLayer>,
    /// Loop-detection signal from Layer 4 (4.6); None elsewhere.
    pub loop_signal: Option<LoopSignal>,
}

/// One SIM layer. Implementations are synchronous and side-effect free:
/// they report findings via [`CheckResult`]; the runner owns timing,
/// budget enforcement, trace recording, and modification mapping.
pub trait SIMCheck: Send + Sync {
    fn check(&self, ctx: &SIMContext<'_>) -> CheckResult;
    /// Full evaluation including sidecar metadata (4.2). Default:
    /// plain [`Self::check`] with no sidecar. Layer 2 overrides.
    fn check_full(&self, ctx: &SIMContext<'_>) -> CheckOutcome {
        CheckOutcome {
            result: self.check(ctx),
            pevg: None,
            attribution: None,
            loop_signal: None,
        }
    }
    fn layer_number(&self) -> u8;
    fn name(&self) -> &str;
    fn is_applicable(&self, _ctx: &SIMContext<'_>) -> bool {
        true
    }
}
