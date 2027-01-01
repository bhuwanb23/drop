//! `PhaseStateMachine` — the central phase/turn/tool state object
//! for a session (sub-phase 3.1). Pure state: no I/O happens here;
//! persistence lives in `transitions.rs`, request assembly in
//! `context.rs`, execution in `runners.rs`/`loop.rs`.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

use agent_core::config::PhasesConfig;
use agent_core::trace::Tracer;
use agent_core::types::{
    ConstraintDocument, DdeCriteria, NodeId, Phase, SessionId, TaskPlan, TaskPlanFull,
    TestRunResult, ValidatedEditPlan, ValidationResult,
};
use chrono::{DateTime, Utc};

use crate::ollama::tiers::TierAssignment;
use crate::toolcall::schemas::tool_definitions_for;

/// Why a phase ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransitionReason {
    /// The phase produced its output.
    NaturalCompletion,
    /// The per-phase turn limit was reached.
    TurnLimitReached,
    /// Token budget pressure forced the move.
    BudgetPressure,
    /// Output validation failed (PLAN structured output).
    ValidationFailure,
    /// User interruption (Ctrl+C).
    UserInterruption,
}

/// Append-only record of one phase activation.
#[derive(Debug, Clone)]
pub struct PhaseRecord {
    /// Phase that was active.
    pub phase: Phase,
    /// When the phase began.
    pub entered_at: DateTime<Utc>,
    /// When the phase ended; `None` while still active.
    pub exited_at: Option<DateTime<Utc>>,
    /// Turns executed in the phase.
    pub turns_used: u8,
    /// Tokens consumed during the phase.
    pub tokens_used: u32,
    /// Why the phase ended; `None` while still active.
    pub transition_reason: Option<TransitionReason>,
    /// One-line summary of what the phase produced.
    pub output_summary: String,
}

/// Per-phase turn counters. Incremented at the START of each turn
/// (a failed turn still consumes its slot — no infinite retries).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TurnCounters {
    /// ORIENT turns begun.
    pub orient_turns: u8,
    /// PLAN turns begun.
    pub plan_turns: u8,
    /// EXECUTE turns begun.
    pub execute_turns: u8,
    /// VERIFY turns begun.
    pub verify_turns: u8,
}

impl TurnCounters {
    /// Turns begun in `phase`.
    pub fn turns_for(&self, phase: Phase) -> u8 {
        match phase {
            Phase::Orient => self.orient_turns,
            Phase::Plan => self.plan_turns,
            Phase::Execute => self.execute_turns,
            Phase::Verify => self.verify_turns,
        }
    }

    /// Count one begun turn in `phase`.
    pub fn increment(&mut self, phase: Phase) {
        match phase {
            Phase::Orient => self.orient_turns = self.orient_turns.saturating_add(1),
            Phase::Plan => self.plan_turns = self.plan_turns.saturating_add(1),
            Phase::Execute => self.execute_turns = self.execute_turns.saturating_add(1),
            Phase::Verify => self.verify_turns = self.verify_turns.saturating_add(1),
        }
    }

    /// Total turns across phases.
    pub fn total(&self) -> u32 {
        u32::from(self.orient_turns)
            + u32::from(self.plan_turns)
            + u32::from(self.execute_turns)
            + u32::from(self.verify_turns)
    }
}

/// Maximum turns allowed per phase (copied from config at start).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PhaseLimits {
    /// ORIENT max turns.
    pub orient_max: u8,
    /// PLAN max turns.
    pub plan_max: u8,
    /// EXECUTE max turns.
    pub execute_max: u8,
    /// VERIFY max turns.
    pub verify_max: u8,
}

impl PhaseLimits {
    /// Max turns for `phase`.
    pub fn max_for(&self, phase: Phase) -> u8 {
        match phase {
            Phase::Orient => self.orient_max,
            Phase::Plan => self.plan_max,
            Phase::Execute => self.execute_max,
            Phase::Verify => self.verify_max,
        }
    }
}

/// Immutable per-phase routing: model, context window, temperature.
#[derive(Debug, Clone)]
pub struct PhaseContextConfig {
    /// Model tier name serving this phase.
    pub model: String,
    /// Context window size in tokens.
    pub context_tokens: u32,
    /// Sampling temperature for this phase.
    pub temperature: f32,
}

/// One entity ORIENT found via tools (sub-phase 3.4 accumulation).
#[derive(Debug, Clone, Default)]
pub struct EntitySummary {
    pub qualified_name: String,
    pub file_path: String,
    pub entity_type: String,
    pub signature: String,
}

/// ORIENT-phase state: the extracted `TaskPlan` once produced,
/// plus everything accumulated from ORIENT tool calls (3.4).
#[derive(Debug, Clone, Default)]
pub struct OrientPhaseState {
    /// Extracted TaskPlan (None until ORIENT completes).
    pub task_plan: Option<TaskPlan>,
    /// True while ORIENT is the active phase.
    pub active: bool,
    /// Entities found by search_code/get_entity so far.
    pub found_entities: Vec<EntitySummary>,
    /// (from, edge_type, to) relationships from callers/deps calls.
    pub explored_edges: Vec<(String, String, String)>,
    /// File path → content hash from get_file (EIL Stage 1 input).
    pub file_signatures: HashMap<PathBuf, String>,
    /// Schema table names seen via get_schema.
    pub schema_tables_seen: Vec<String>,
    /// search_code queries submitted during ORIENT.
    pub search_queries_made: Vec<String>,
    /// Tool calls made during ORIENT (anti-premature guard input).
    pub total_tool_calls: u32,
    /// Out-of-scope tool violations (edit_file/task_complete attempts).
    pub violation_count: u32,
}

/// PLAN-A/B/C step machine position (sub-phase 3.5). Simple tasks
/// run `Combined` (A+B+C in one call); Moderate runs A+B in the
/// first PLAN turn then C; Complex runs A, B, C on separate turns.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum PlanStep {
    #[default]
    Combined,
    A,
    B,
    C,
    Done,
}

/// PLAN-phase state: the validated plan being built.
#[derive(Debug, Clone, Default)]
pub struct PlanPhaseState {
    /// Validated plan (None until PLAN completes).
    pub validated_edit_plan: Option<ValidatedEditPlan>,
    /// Structured-call attempts made.
    pub structured_attempts: u32,
    /// Correction attempts consumed by the last structured call.
    pub correction_attempts: u32,
    /// TDG-builder output (sub-phase 3.5); EXECUTE reads this.
    pub task_plan_full: Option<TaskPlanFull>,
    /// PLAN-A constraint document (persisted + EXECUTE-injected).
    pub constraint_document: Option<ConstraintDocument>,
    /// PLAN-B verdict (advisory).
    pub validation_result: Option<ValidationResult>,
    /// Current A/B/C step (initialized from TaskPlan complexity).
    pub plan_step: PlanStep,
    /// True once the protocol step was initialized this session.
    pub protocol_started: bool,
    /// DFPEP entity list (PLAN-B input / approved-list fallback).
    pub dfpep_entity_list: Vec<String>,
    /// Approved entity list merged from PLAN-B into PLAN-C input.
    pub approved_entity_list: Vec<String>,
    /// Sum of PLAN model-call tokens (trace accounting).
    pub plan_tokens_total: u32,
}

/// EXECUTE-phase state: TDG progression bookkeeping.
#[derive(Debug, Clone, Default)]
pub struct ExecutePhaseState {
    /// Index into `topological_order` currently being worked.
    pub current_node_index: usize,
    /// Nodes the completion detector has confirmed (3.6).
    pub completed_node_ids: HashSet<NodeId>,
    /// Turns spent per node (stuck-node signal).
    pub node_attempts: HashMap<NodeId, u8>,
    /// Latest `run_tests` result attributed per node (3.6).
    pub last_test_results: HashMap<NodeId, TestRunResult>,
    /// Nodes whose latest test run postdates their last edit
    /// (detector mid-chain guard, 3.6).
    pub test_after_edit: HashSet<NodeId>,
    /// Every successfully edited/created file this session.
    pub session_edited_files: Vec<String>,
    /// `git_commit` hashes recorded this session.
    pub session_commits: Vec<String>,
    /// The `task_complete` gate accepted at least once.
    pub task_complete_accepted: bool,
    /// All TDG nodes (or groups) confirmed complete.
    pub all_nodes_complete: bool,
    /// Most recent edit failure, surfaced in EXECUTE hints.
    pub last_edit_failure: Option<String>,
    /// Most recent `task_complete` rejection criteria.
    pub last_task_complete_rejection: Option<Vec<String>>,
    /// Checkpoint snapshots written so far.
    pub checkpoint_count: u32,
    /// True while a tool-call round is in flight.
    pub in_tool_round: bool,
    /// Consecutive EXECUTE turns with zero forward signals (4.2).
    pub consecutive_no_progress_turns: u32,
    /// Last computed PEVG score (4.2; trending baseline).
    pub last_pevg_score: Option<f32>,
    /// Last computed PEVG state band (4.2).
    pub last_pevg_state: Option<crate::pha::sim::pevg::PevgState>,
    /// Most recent FLAE attribution (4.2; consumed by Layers 3/6).
    pub last_attribution: Option<crate::pha::sim::types::FailureLayer>,
    /// PEVG score from two turns ago (4.3 TECCS spike baseline).
    pub second_to_last_pevg_score: Option<f32>,
    /// Per-node: all covering tests passed at least once (4.3
    /// Trigger 2 fires only on the first pass per node).
    pub node_ever_had_all_tests_pass: Vec<bool>,
    /// Consecutive turns the tests-passing node has had all
    /// covering tests passing (4.3 frozen-solution counter).
    pub turns_on_node_with_tests_passing: u8,
    /// Node the turns-passing counter belongs to (reset on switch).
    pub tests_passing_node: Option<NodeId>,
    /// Git commit hashes of TECCS checkpoints this session (4.3).
    pub checkpoint_commits: Vec<String>,
    /// Model-tier escalations used this session (4.4 retry rule).
    pub retry_count_this_session: u8,
    /// Model-tier escalations used per TDG node (4.4 retry rule).
    pub retry_count_per_node: HashMap<NodeId, u8>,
    /// Tier to use for the upcoming EXECUTE model call when an
    /// escalation is active (4.4; consumed as cooldown decrements).
    pub pending_model_escalation: Option<u8>,
    /// EXECUTE turns left at the escalated tier (4.4; decrements
    /// each turn, pending clears when it reaches 0).
    pub escalation_cooldown_turns_remaining: u8,
    /// Consecutive turns with plan drift detected (4.5 Plan
    /// Anchor; loop-persisted from the check's effective count).
    pub drift_consecutive_turns: u8,
    /// Consecutive turns with any loop signal (4.6 MLLD;
    /// loop-persisted from the sidecar; reset on a clean Pass).
    pub consecutive_loop_turns: u8,
    /// One-shot TECCS checkpoint request armed by Layer 4's
    /// edit-revert detection (4.6); consumed next turn.
    pub teccs_trigger_requested: bool,
    /// Pre-flight failure counts per `(path, error_type)` from
    /// the edit tools' gate (4.7); drained from the recorder at
    /// each SIM step, reset per file on a successful apply.
    /// Values are `(count, last detail message)`.
    pub preflight_failure_counts: HashMap<(String, String), (u8, String)>,
    /// Query-embedding cache for Layer 4 semantic search (4.6).
    /// Perf-only — deliberately NOT persisted (recomputed after
    /// resume; bounded, see `ensure_embeddings`).
    pub loop_embedding_cache: HashMap<String, Vec<f32>>,
}

impl ExecutePhaseState {
    /// Count of detector-confirmed nodes.
    pub fn completed_count(&self) -> usize {
        self.completed_node_ids.len()
    }
}

/// VERIFY-phase state: completion-evidence-lite (MVP) + cycle count.
#[derive(Debug, Clone, Default)]
pub struct VerifyPhaseState {
    /// VERIFY→EXECUTE→VERIFY cycles used (max 2).
    pub cycles: u8,
    /// Model's completion summary once `task_complete` is accepted.
    pub completion_summary: Option<String>,
    /// Files reported edited this session (from trace, MVP gate).
    pub edited_files: Vec<String>,
    /// True once a passing `run_tests` result was observed.
    pub tests_passed: bool,
    /// Criterion names from the most recent VERIFY rejection (3.7).
    pub last_rejection: Option<Vec<String>>,
    /// Most recent typed DDE evaluation (3.7).
    pub last_dde: Option<DdeCriteria>,
    /// Every DDE evaluation this session (3.8 checkpoint blob).
    pub dde_history: Vec<DdeCriteria>,
    /// `entities_modified` from the model's task_complete call (3.7).
    pub entities_modified: Vec<String>,
    /// CompletionEvidence already written this session (3.7 guard).
    pub evidence_written: bool,
}

/// The phase state machine for one session. Constructed at session
/// start (synchronous, no I/O); `current_phase` begins at Orient.
pub struct PhaseStateMachine {
    /// Currently active phase (single source of truth).
    pub current_phase: Phase,
    /// Append-only log of every phase activation.
    pub phase_history: Vec<PhaseRecord>,
    /// ORIENT-specific state.
    pub orient_state: OrientPhaseState,
    /// PLAN-specific state.
    pub plan_state: PlanPhaseState,
    /// EXECUTE-specific state.
    pub execute_state: ExecutePhaseState,
    /// VERIFY-specific state.
    pub verify_state: VerifyPhaseState,
    /// Per-phase turn counters.
    pub turn_counters: TurnCounters,
    /// Per-phase turn limits from config.
    pub phase_limits: PhaseLimits,
    /// Per-phase routing (model/context/temperature), immutable.
    pub context_configs: HashMap<Phase, PhaseContextConfig>,
    /// Tier model names `[tier1, tier2, tier3]` (4.4: resolves
    /// retry-rule escalations to a concrete model name).
    tier_models: [String; 3],
    /// Owning session.
    pub session_id: SessionId,
    /// Action-trace recorder.
    pub tracer: Arc<Tracer>,
    /// Developer's raw task text.
    task_description: String,
    /// Tokens accumulated per phase (for PhaseRecord accounting).
    phase_tokens: HashMap<Phase, u32>,
    /// Cached serialized tool schemas per phase (built once).
    tool_schema_json: HashMap<Phase, String>,
}

impl PhaseStateMachine {
    /// Create a machine in the Orient phase. Synchronous and fast:
    /// no network calls, no database writes.
    pub fn new(
        session_id: SessionId,
        task_description: String,
        config: &PhasesConfig,
        assignment: &TierAssignment,
        tracer: Arc<Tracer>,
    ) -> Self {
        let context_configs: HashMap<Phase, PhaseContextConfig> = HashMap::from([
            (
                Phase::Orient,
                PhaseContextConfig {
                    model: assignment.tier1_model.clone(),
                    context_tokens: config.orient_context_tokens,
                    temperature: 0.7,
                },
            ),
            (
                Phase::Plan,
                PhaseContextConfig {
                    model: assignment.tier2_model.clone(),
                    context_tokens: config.plan_context_tokens,
                    temperature: 0.1,
                },
            ),
            (
                Phase::Execute,
                PhaseContextConfig {
                    // 4.4: EXECUTE normally runs Tier 2; Tier 3 is
                    // the retry-rule escalation rung.
                    model: assignment.tier2_model.clone(),
                    context_tokens: config.execute_context_tokens,
                    temperature: 0.3,
                },
            ),
            (
                Phase::Verify,
                PhaseContextConfig {
                    model: assignment.tier1_model.clone(),
                    context_tokens: config.verify_context_tokens,
                    temperature: 0.2,
                },
            ),
        ]);
        let mut tool_schema_json: HashMap<Phase, String> = HashMap::new();
        for phase in [Phase::Orient, Phase::Plan, Phase::Execute, Phase::Verify] {
            // PLAN is tool-free by design (structured phase): its
            // cached schema is always the empty array, regardless
            // of the dispatcher's read-tool listing for the phase.
            let serialized = if phase == Phase::Plan {
                "[]".to_string()
            } else {
                serde_json::to_string(&tool_definitions_for(phase))
                    .unwrap_or_else(|_| "[]".to_string())
            };
            tool_schema_json.insert(phase, serialized);
        }
        let now = Utc::now();
        Self {
            current_phase: Phase::Orient,
            phase_history: vec![PhaseRecord {
                phase: Phase::Orient,
                entered_at: now,
                exited_at: None,
                turns_used: 0,
                tokens_used: 0,
                transition_reason: None,
                output_summary: String::new(),
            }],
            orient_state: OrientPhaseState {
                task_plan: None,
                active: true,
                ..Default::default()
            },
            plan_state: PlanPhaseState::default(),
            execute_state: ExecutePhaseState::default(),
            verify_state: VerifyPhaseState::default(),
            turn_counters: TurnCounters::default(),
            phase_limits: PhaseLimits {
                orient_max: config.orient_max_turns,
                plan_max: config.plan_max_turns,
                execute_max: config.execute_max_turns,
                verify_max: config.verify_max_turns,
            },
            context_configs,
            tier_models: [
                assignment.tier1_model.clone(),
                assignment.tier2_model.clone(),
                assignment.tier3_model.clone(),
            ],
            session_id,
            tracer,
            task_description,
            phase_tokens: HashMap::new(),
            tool_schema_json,
        }
    }

    /// The developer's raw task description.
    pub fn task_description(&self) -> &str {
        &self.task_description
    }

    /// Model name for a tier (1..=3); `None` outside the ladder.
    pub fn tier_model(&self, tier: u8) -> Option<&str> {
        match tier {
            1..=3 => Some(self.tier_models[usize::from(tier - 1)].as_str()),
            _ => None,
        }
    }

    /// Model serving `phase`.
    pub fn model_for_phase(&self, phase: Phase) -> &str {
        self.context_configs
            .get(&phase)
            .map_or("", |config| config.model.as_str())
    }

    /// Context window (tokens) for `phase`; 0 when unconfigured.
    pub fn context_tokens_for_phase(&self, phase: Phase) -> u32 {
        self.context_configs
            .get(&phase)
            .map_or(0, |config| config.context_tokens)
    }

    /// Sampling temperature for `phase`.
    pub fn temperature_for_phase(&self, phase: Phase) -> f32 {
        self.context_configs
            .get(&phase)
            .map_or(0.0, |config| config.temperature)
    }

    /// Cached serialized Ollama tool schemas for `phase` (built once
    /// at construction — byte-identical on every call).
    pub fn tool_schema_json(&self, phase: Phase) -> &str {
        self.tool_schema_json
            .get(&phase)
            .map_or("[]", String::as_str)
    }

    /// True when the active phase has used all its turns.
    pub fn at_turn_limit(&self) -> bool {
        self.turn_counters.turns_for(self.current_phase)
            >= self.phase_limits.max_for(self.current_phase)
    }

    /// Accumulate token consumption against `phase`.
    pub fn record_tokens(&mut self, phase: Phase, tokens: u32) {
        *self.phase_tokens.entry(phase).or_insert(0) += tokens;
    }

    /// Tokens accumulated against `phase`.
    pub fn tokens_for_phase(&self, phase: Phase) -> u32 {
        self.phase_tokens.get(&phase).copied().unwrap_or(0)
    }

    /// One-line summary of what `phase` produced (for PhaseRecord).
    pub fn output_summary_for(&self, phase: Phase) -> String {
        match phase {
            Phase::Orient => match &self.orient_state.task_plan {
                Some(plan) => format!(
                    "TaskPlan: {} target(s), {} dependenc(y/ies), {:?} complexity",
                    plan.target_entities.len(),
                    plan.dependency_entities.len(),
                    plan.estimated_complexity
                ),
                None => "TaskPlan: none extracted".to_string(),
            },
            Phase::Plan => match &self.plan_state.validated_edit_plan {
                Some(plan) => format!(
                    "ValidatedEditPlan: {} node(s), {} parallel group(s)",
                    plan.nodes.len(),
                    plan.parallel_groups.len()
                ),
                None => "ValidatedEditPlan: none".to_string(),
            },
            Phase::Execute => format!(
                "{}/{} nodes complete",
                self.execute_state.completed_count(),
                self.plan_state
                    .validated_edit_plan
                    .as_ref()
                    .map_or(0, |plan| plan.topological_order.len())
            ),
            Phase::Verify => match &self.verify_state.completion_summary {
                Some(summary) => format!("Complete: {summary}"),
                None => "Verification incomplete".to_string(),
            },
        }
    }
}
