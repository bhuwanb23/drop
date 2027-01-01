//! PHA (Phased Harness Architecture) — the phase state machine and
//! session main loop (sub-phase 3.1).
//!
//! The state machine is the structural ground truth for which phase
//! is active, how many turns each phase has used, and which tools
//! and model tier apply. Prompts describe the phase to the model;
//! this module enforces it mechanically (turn limits, per-phase tool
//! authorization via the 2.4 dispatcher, transition records).

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use agent_core::config::BudgetConfig;
use agent_core::types::BudgetTracker;
use knowledge::dfpep::DFPEPConfig;
use rusqlite::Connection;
use tools::ToolContext;

use crate::ollama::llm::LLMClient;
use crate::toolcall::Dispatcher;

pub mod accumulate;
pub mod checkpoint;
pub mod context;
pub mod dde;
pub mod detect;
pub mod evidence;
pub mod execute;
pub mod extract;
pub mod git_checkpoint;
pub mod heuristic;
pub mod hints;
pub mod history_replay;
pub mod r#loop;
pub mod orient;
pub mod plan;
pub mod plan_store;
pub mod plan_turn;
pub mod resume;
pub mod resume_check;
pub mod resume_rebuild;
pub mod runners;
pub mod sim;
pub mod state;
pub mod tdg;
pub mod tdg_topo;
pub mod transitions;
pub mod verify;

pub use state::{PhaseRecord, PhaseStateMachine, TransitionReason};

/// Terminal outcome of a session main-loop run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoopResult {
    /// `task_complete` accepted in VERIFY.
    TaskComplete,
    /// VERIFY turn limit reached with fraction >= 0.75 and < 3
    /// failing tests: completed with caveats (3.7).
    PartialComplete,
    /// Phases exhausted without accepted completion.
    Halted,
    /// Token budget reached Exhausted.
    BudgetExhausted,
    /// Fatal error (Ollama unreachable, database, internal).
    Failed,
    /// User interruption (Ctrl+C path).
    Interrupted,
}

/// Knobs for one `run_session` invocation.
pub struct SessionLoopParams {
    /// Max tool-call rounds per turn (2.4 round manager).
    pub max_rounds: u32,
    /// Tool-result content cap per injection (chars).
    pub max_content_chars: usize,
    /// Structured-output correction attempts per PLAN call.
    pub plan_max_corrections: u32,
    /// DFPEP walk configuration for ORIENT→PLAN seeding.
    pub dfpep_config: DFPEPConfig,
    /// EXECUTE checkpoint snapshot interval (turns).
    pub checkpoint_interval_turns: u8,
    /// Token-budget buckets per complexity; the PLAN stage stages
    /// the adopted session budget from here (sub-phase 3.10 fix:
    /// previously hardcoded in the TDG builder, ignoring config).
    pub budget_config: BudgetConfig,
    /// SIM pipeline runner (4.1), built over the session tracer and
    /// the `[phases]` budget/interval settings.
    pub sim_runner: Arc<sim::SIMRunner>,
    /// Fastembed-tier embedding provider for Layer-4 query
    /// similarity (4.6); `None` for Ollama-kind/absent (lexical
    /// fallback in the detector). CLI wires `Some` only when the
    /// tier selection is Fastembed.
    pub embedding_provider: Option<Arc<dyn knowledge::embed::EmbeddingProvider>>,
    /// Shared Layer-5 pre-flight gate (4.7): the same Arc the edit
    /// tools write through; the loop drains its recorder each turn.
    pub preflight_gate: Arc<sim::PreflightGate>,
    /// External cancel flag (tests/future signal plumbing; the
    /// agent-cli Ctrl+C handler exits the process directly, and
    /// the orphan sweep recovers the session afterwards).
    pub cancel: Arc<AtomicBool>,
}

/// Synchronous entry point for the sync CLI (`agent run`): builds
/// a tokio runtime and blocks on [`r#loop::run_session`]. Returns
/// `LoopResult::Failed` if the runtime cannot be built.
pub fn run_session_blocking(
    state: &mut PhaseStateMachine,
    conn: &Connection,
    client: &Arc<LLMClient>,
    dispatcher: &Dispatcher,
    tool_ctx: &ToolContext,
    budget: &Arc<Mutex<BudgetTracker>>,
    params: &SessionLoopParams,
) -> LoopResult {
    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => {
            log::error!("failed to build tokio runtime for session loop: {error}");
            return LoopResult::Failed;
        }
    };
    runtime.block_on(r#loop::run_session(
        state, conn, client, dispatcher, tool_ctx, budget, params,
    ))
}

/// Resume variant of [`run_session_blocking`]: seeds the loop's
/// conversation histories with trace-replayed messages for the
/// resume phase (sub-phase 3.8).
#[allow(clippy::too_many_arguments)]
pub fn run_session_resumed_blocking(
    state: &mut PhaseStateMachine,
    conn: &Connection,
    client: &Arc<LLMClient>,
    dispatcher: &Dispatcher,
    tool_ctx: &ToolContext,
    budget: &Arc<Mutex<BudgetTracker>>,
    params: &SessionLoopParams,
    seed: std::collections::HashMap<agent_core::types::Phase, Vec<crate::ollama::llm::ChatMessage>>,
) -> LoopResult {
    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => {
            log::error!("failed to build tokio runtime for resumed session loop: {error}");
            return LoopResult::Failed;
        }
    };
    runtime.block_on(r#loop::run_session_seeded(
        state, conn, client, dispatcher, tool_ctx, budget, params, seed,
    ))
}
