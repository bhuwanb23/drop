use std::collections::HashMap;
use std::path::PathBuf;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use super::ids::SessionId;
use super::macros::str_enum;
use super::primitives::{BudgetState, Phase, TaskComplexity};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Session {
    pub session_id: SessionId,
    pub task_description: String,
    pub status: SessionStatus,
    pub phase: Phase,
    pub complexity: Option<TaskComplexity>,
    pub token_budget: u32,
    pub tokens_used: u32,
    /// Embedding/session-overhead tokens, kept out of the per-task
    /// budget (sub-phase 2.6); persisted via `flush_overhead`.
    #[serde(default)]
    pub overhead_tokens: u32,
    pub total_turns: u32,
    pub phase_turns: u32,
    pub tier1_model: String,
    pub tier2_model: String,
    pub tier3_model: String,
    pub git_branch: String,
    pub git_commit: String,
    pub project_root: PathBuf,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub completed_at: Option<DateTime<Utc>>,
    pub budget_tracker: BudgetTracker,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SessionStatus {
    Running,
    Completed,
    Failed,
    Halted,
    Resumed,
}

str_enum!(SessionStatus {
    Running => "RUNNING",
    Completed => "COMPLETED",
    Failed => "FAILED",
    Halted => "HALTED",
    Resumed => "RESUMED",
});

/// Live budget state machine. Transition logic is added in `agent-core` CGL.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BudgetTracker {
    pub task_budget: u32,
    pub tokens_used: u32,
    pub current_state: BudgetState,
    /// (state, turn number) for each transition.
    pub state_history: Vec<(BudgetState, u32)>,
    pub circuit_breaker: CircuitBreakerState,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CircuitBreakerState {
    pub error_counts: HashMap<String, u32>,
    pub trip_state: CircuitTripState,
    pub tripped_at: Option<DateTime<Utc>>,
    pub cooldown_until: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CircuitTripState {
    #[default]
    Closed,
    SoftTripped,
    MediumTripped,
    HardTripped,
}

str_enum!(CircuitTripState {
    Closed => "CLOSED",
    SoftTripped => "SOFT_TRIPPED",
    MediumTripped => "MEDIUM_TRIPPED",
    HardTripped => "HARD_TRIPPED",
});

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhaseState {
    pub phase: Phase,
    pub turn_count: u8,
    pub max_turns: u8,
    pub context_token_budget: u32,
    pub tool_names_available: Vec<String>,
    pub model_tier: u8,
    pub entered_at: DateTime<Utc>,
}
