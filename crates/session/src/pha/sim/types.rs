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
    InjectedPlanAnchor,
    InjectedCorrectionHint(String),
    SavedCheckpoint,
    /// History trimmed by this many messages (guide adaptation: the count
    /// travels with the action so the loop can apply the trim).
    ContextTrimmed(u32),
    None,
}

impl SIMAction {
    pub fn as_str(&self) -> Option<String> {
        match self {
            SIMAction::InjectedPlanAnchor => Some("INJECTED_PLAN_ANCHOR".into()),
            SIMAction::InjectedCorrectionHint(_) => Some("INJECTED_CORRECTION_HINT".into()),
            SIMAction::SavedCheckpoint => Some("SAVED_CHECKPOINT".into()),
            SIMAction::ContextTrimmed(n) => Some(format!("CONTEXT_TRIMMED({n})")),
            SIMAction::None => None,
        }
    }
}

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
            CheckResult::Checkpoint { description } => Some(description.as_str()),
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
    InjectPlanAnchor,
    InjectCorrectionHint(String),
    SetIsNodeFirstTurn(bool),
    TrimHistory(usize),
    ForceNodeContext(NodeId),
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

/// Everything one `SIMRunner::run` produced for a turn.
#[derive(Debug, Clone)]
pub struct SimRunVerdict {
    pub layer_results: [CheckResult; 7],
    pub overall: SimOutcome,
    pub context_modifications: Vec<ContextModification>,
    pub total_duration_ms: u64,
    pub budget_exceeded: bool,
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
}

/// One SIM layer. Implementations are synchronous and side-effect free:
/// they report findings via [`CheckResult`]; the runner owns timing,
/// budget enforcement, trace recording, and modification mapping.
pub trait SIMCheck: Send + Sync {
    fn check(&self, ctx: &SIMContext<'_>) -> CheckResult;
    fn layer_number(&self) -> u8;
    fn name(&self) -> &str;
    fn is_applicable(&self, _ctx: &SIMContext<'_>) -> bool {
        true
    }
}
