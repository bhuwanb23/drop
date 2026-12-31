//! Structured state updates sent to the TUI beside log entries
//! (sub-phase 3.9: extended from the 0.6 skeleton set with
//! per-iteration token consumption, model-call lifecycle, TDG
//! progress lists, embedding/indexing progress, active-model
//! changes, session completion, and popup requests). Derived
//! from trace events in `Tracer::state_update_for`, plus direct
//! `Tracer::send_state` calls from producers that know more
//! than the trace row (loop pin tokens, TDG name lists).

use serde::{Deserialize, Serialize};

use crate::types::{BudgetState, Phase, SessionStatus};

/// A request for the TUI to show a blocking popup.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum PopupKind {
    /// Elevated tool awaiting confirmation. Tier 2 = single-key
    /// y/n; tier 3 = typed "allow".
    ConfirmCommand { command: String, tier: u8 },
    /// Task declared infeasible (ESCE); informational.
    ImpossibilityDeclared { summary: String },
    /// Resume consistency warnings; informational.
    ConsistencyWarning { warnings: Vec<String> },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum StateUpdate {
    PhaseChanged(Phase),
    Turns {
        current: u32,
        max: u32,
        total: u32,
    },
    /// Cumulative tokens after a model call (loop pin, per
    /// iteration).
    TokensConsumed {
        used: u32,
        total: u32,
        state: BudgetState,
    },
    /// Budget state transition (from `BudgetStateChanged` trace).
    BudgetUpdated {
        used: u32,
        total: u32,
        state: BudgetState,
    },
    ModelCallStarted {
        model_name: String,
        phase: Phase,
    },
    ModelCallCompleted {
        prompt_tokens: u32,
        completion_tokens: u32,
        duration_ms: u64,
    },
    SessionComplete {
        status: SessionStatus,
        nodes_completed: u32,
        nodes_total: u32,
    },
    /// Full TDG name lists for the info panel task overview.
    TdgProgress {
        completed_names: Vec<String>,
        current: Option<String>,
        remaining_names: Vec<String>,
    },
    PevgUpdated(f32),
    /// A SIM run finished with a non-clean outcome (4.1): Block,
    /// Checkpoint, modifications applied, or budget exceeded.
    /// All-pass Proceed runs emit nothing (no UI/CI noise).
    SimRun {
        overall: String,
        passed: u32,
        total_ms: u64,
        budget_exceeded: bool,
    },
    ToolStarted(String),
    ToolEnded {
        success: bool,
        cache_hit: bool,
    },
    Entity {
        name: String,
        done: u32,
        total: u32,
    },
    EmbeddingProgress {
        completed: u32,
        total: u32,
        model_name: String,
    },
    EmbeddingComplete {
        total: u32,
        model_name: String,
        duration_seconds: u32,
    },
    IndexingProgress {
        completed: u32,
        total: u32,
    },
    IndexingComplete {
        total_entities: u32,
    },
    ActiveModelChanged {
        tier1: String,
        tier2: String,
        tier3: String,
        embedding: String,
    },
    PopupRequest {
        kind: PopupKind,
    },
}
