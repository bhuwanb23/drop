//! Rich input events accepted by the `Tracer`.
//!
//! `ActionType` is the short database discriminant. `TraceEvent` carries the
//! fields that a caller knows at the moment an event happens.

use std::collections::HashMap;
use std::fmt;
use std::path::PathBuf;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::types::{
    BudgetState, CircuitTripState, CompletionVerdict, EosbRerunResult, EosbTriggerType,
    EsceConfidence, EsceLayer, ExtractionStrategy, FailureClass, GdesFinding,
    ImpossibilityDeclaration, NodeId, Phase, SessionId, SessionStatus, Severity, TaskComplexity,
    TaskPlan, TaskPlanFull, TestStatus, TigFinding, TigOverallVerdict,
};

macro_rules! simple_enum {
    ($name:ident { $($variant:ident => $text:literal),+ $(,)? }) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
        pub enum $name { $($variant),+ }
        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(match self { $(Self::$variant => $text),+ })
            }
        }
    };
}

simple_enum!(ModelResponseType {
    TextOnly => "TEXT_ONLY",
    ToolCall => "TOOL_CALL",
    ToolCallWithText => "TOOL_CALL_WITH_TEXT",
    Error => "ERROR",
});

simple_enum!(SimVerdict {
    Pass => "PASS",
    Warn => "WARN",
    Block => "BLOCK",
    Checkpoint => "CHECKPOINT",
});

simple_enum!(EilFindingType {
    DerivedFile => "DERIVED_FILE",
    Freshness => "FRESHNESS",
    FuzzyMatch => "FUZZY_MATCH",
    Placeholder => "PLACEHOLDER",
    Style => "STYLE",
    Other => "OTHER",
});

simple_enum!(EilAction {
    Blocked => "BLOCKED",
    AutoCorrected => "AUTO_CORRECTED",
    Warned => "WARNED",
    Allowed => "ALLOWED",
});

simple_enum!(PhaseTransitionReason {
    NaturalCompletion => "NATURAL_COMPLETION",
    TurnLimitReached => "TURN_LIMIT_REACHED",
    BudgetPressure => "BUDGET_PRESSURE",
    ValidationFailed => "VALIDATION_FAILED",
    UserInterruption => "USER_INTERRUPTION",
});

simple_enum!(CompactionTrigger {
    WarnThreshold => "WARN_THRESHOLD",
    MandatoryThreshold => "MANDATORY_THRESHOLD",
    TurnLimit => "TURN_LIMIT",
    StateDrift => "STATE_DRIFT",
});

simple_enum!(GitOperation {
    Commit => "COMMIT",
    Branch => "BRANCH",
    StageFile => "STAGE_FILE",
    UnstageFile => "UNSTAGE_FILE",
    Stash => "STASH",
    PrCreated => "PR_CREATED",
});

/// Per-layer result row inside a `SimRunCompleted` aggregate event (4.1).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SimLayerTrace {
    pub layer: u8,
    pub name: String,
    pub verdict: String,
    pub message: Option<String>,
    pub action_taken: Option<String>,
    pub duration_ms: u64,
    /// FLAE attribution label (`"LAYER_2"` etc.; Layer 2 only, 4.4).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attribution: Option<String>,
    /// Retry-rule counters entering the turn (Layer 2 only, 4.4).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retry_count_this_node: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retry_count_this_session: Option<u32>,
    /// Target tier when the retry rule escalates (Layer 2 only, 4.4).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub escalation_target_tier: Option<u8>,
}

/// One event from any of the 15 trace categories.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "event")]
pub enum TraceEvent {
    ToolCalled {
        call_id: Uuid,
        tool_name: String,
        parameters: serde_json::Value,
        phase: Phase,
        turn_number: u32,
    },
    ToolResultReceived {
        call_id: Uuid,
        tool_name: String,
        trl_stage_reached: u8,
        success: bool,
        output: serde_json::Value,
        error: Option<String>,
        esce_layer: Option<EsceLayer>,
        duration_ms: u64,
        cache_hit: bool,
    },
    ModelResponseReceived {
        model_name: String,
        tier: u8,
        tokens_in_prompt: u32,
        tokens_in_completion: u32,
        tokens_total: u32,
        response_type: ModelResponseType,
        tool_call_count: u32,
        duration_ms: u64,
        finish_reason: String,
    },
    ModelCallStarted {
        request_id: Uuid,
        model_name: String,
        phase: Phase,
        tool_count: u32,
        message_count: u32,
        temperature: f32,
        max_tokens: Option<u32>,
    },
    ModelCallCompleted {
        request_id: Uuid,
        done_reason: String,
        prompt_tokens: u32,
        completion_tokens: u32,
        total_tokens: u32,
        stream_duration_ms: u64,
        first_token_latency_ms: u64,
        retry_count: u32,
        tool_calls_requested: u32,
        text_content_length: u32,
        estimated_prompt_tokens: u32,
        token_count_estimated: bool,
    },
    SimCheckRan {
        sim_layer: u8,
        check_name: String,
        verdict: SimVerdict,
        evidence: Option<String>,
        action_taken: Option<String>,
        pevg_score: f32,
        forward_signals: u32,
        backward_signals: u32,
    },
    /// Aggregate record of one full SIM pipeline run (4.1): every layer's
    /// verdict plus timing/budget outcome for this turn.
    SimRunCompleted {
        layer_results: Vec<SimLayerTrace>,
        overall: String,
        total_duration_ms: u64,
        budget_exceeded: bool,
        context_modifications_count: u32,
        pevg_score: Option<f32>,
    },
    /// FLAE retry rule fired: model tier escalated for the next
    /// EXECUTE call (4.4). `attribution` is the `FailureLayer`
    /// label (`"LAYER_2"`); the session crate owns that enum, so
    /// the event carries its string form.
    ModelTierEscalation {
        session_id: SessionId,
        turn_number: u32,
        from_tier: u8,
        to_tier: u8,
        attribution: String,
        pevg_at_escalation: f32,
        retry_count_this_node: u8,
        retry_count_this_session: u8,
    },
    /// Layer-3 plan-anchor history trim applied by the loop (4.5);
    /// `messages_removed` is the count actually dropped.
    ContextTrimmed {
        session_id: SessionId,
        turn_number: u32,
        messages_removed: u32,
        drift_consecutive_turns: u8,
        reason: String,
    },
    EilFinding {
        eil_stage: u8,
        stage_name: String,
        file_path: PathBuf,
        finding_type: EilFindingType,
        severity: Severity,
        description: String,
        action_taken: EilAction,
        correction_detail: Option<String>,
    },
    BardClassification {
        test_id: String,
        baseline_status: TestStatus,
        current_status: TestStatus,
        classification: FailureClass,
        rerun_count: u32,
        rationale: String,
    },
    TigVerdict {
        test_file: PathBuf,
        verdict: TigOverallVerdict,
        nqd_score: i32,
        findings: Vec<TigFinding>,
    },
    EosbEvent {
        trigger_type: EosbTriggerType,
        user_message_excerpt: String,
        rerun_performed: bool,
        rerun_result: EosbRerunResult,
        override_accepted: bool,
    },
    BudgetStateChanged {
        previous_state: BudgetState,
        new_state: BudgetState,
        tokens_at_transition: u32,
        budget_total: u32,
        fraction_consumed: f32,
    },
    CircuitBreakerFired {
        error_type: String,
        consecutive_count: u32,
        trip_level: CircuitTripState,
        cooldown_until: Option<DateTime<Utc>>,
    },
    PhaseTransition {
        from_phase: Phase,
        to_phase: Phase,
        turns_in_from_phase: u32,
        tokens_in_from_phase: u32,
        reason: PhaseTransitionReason,
        output_summary: String,
    },
    /// Recorded at the start of every phase turn (sub-phase 3.1):
    /// the turn counter was incremented before the model call.
    TurnStarted {
        phase: Phase,
        turn_number: u32,
        phase_turn: u8,
    },
    /// ORIENT turn began (sub-phase 3.4): hints computed for it.
    OrientTurnStarted {
        turn_number: u32,
        is_final_turn: bool,
        accumulated_entity_count: u32,
    },
    /// One TaskPlan extraction attempt finished (3.4). `succeeded`
    /// is true only for structured (JSON block / inline) wins;
    /// heuristic-only results record `succeeded: false`.
    OrientExtractionAttempted {
        strategy: Option<ExtractionStrategy>,
        succeeded: bool,
        quality_score: Option<f32>,
    },
    /// ORIENT produced its final TaskPlan (3.4).
    OrientComplete {
        task_plan: TaskPlan,
        extraction_strategy: ExtractionStrategy,
        quality_score: f32,
        turns_used: u32,
        total_tool_calls: u32,
        forced_completion: bool,
    },
    /// A PLAN-A/B/C step began (sub-phase 3.5); step 1/2/3 = A/B/C.
    PlanStepStarted {
        step: u8,
        turn_number: u8,
        tokens_so_far: u32,
    },
    /// PLAN-A finished extracting constraints (3.5).
    PlanAConstraintsExtracted {
        constraint_count: u32,
        constraint_types: Vec<String>,
        tokens_used: u32,
    },
    /// PLAN-B validation verdict (3.5; advisory, never blocks).
    PlanBValidationResult {
        passed: bool,
        violation_count: u32,
        approved_entity_count: u32,
        tokens_used: u32,
    },
    /// PLAN-C structured call outcome (3.5).
    PlanCStructuredOutputResult {
        success: bool,
        correction_attempts: u32,
        extraction_used: bool,
        node_count: u32,
        edge_count: u32,
        tokens_used: u32,
    },
    /// PLAN phase completed with its TaskPlanFull artifact (3.5).
    PlanComplete {
        task_plan_full: Box<TaskPlanFull>,
        complexity: TaskComplexity,
        node_count: u32,
        parallel_group_count: u32,
        multi_agent_viable: bool,
        total_turns: u8,
        total_tokens: u32,
        plan_quality_score: f32,
    },
    /// EXECUTE turn starting on a TDG node (3.6).
    ExecuteTurnStarted {
        turn_number: u8,
        node_index: u32,
        node_qualified_name: String,
        completed_nodes_count: u32,
        nodes_total: u32,
        budget_state: BudgetState,
    },
    /// Completion detector fired for a TDG node (3.6).
    NodeCompletionDetected {
        node_id: NodeId,
        node_qualified_name: String,
        detection_criterion: Vec<String>,
        turn_number: u8,
        tests_passed: u32,
        completed_nodes_count: u32,
        nodes_total: u32,
    },
    /// Progression advanced to the next TDG node (3.6).
    NodeAdvanced {
        from_node_id: NodeId,
        to_node_id: NodeId,
        remaining_nodes: u32,
    },
    /// EXECUTE checkpoint persisted (3.6; TECCS fields added 4.3).
    Checkpoint {
        checkpoint_number: u32,
        description: String,
        completed_nodes: Vec<String>,
        last_commit: Option<String>,
        /// TECCS trigger label (`PEVG_SPIKE`, `ALL_TESTS_PASS`,
        /// `INTERVAL_REACHED`, `PRE_RISKY_ACTION`) or the plain
        /// checkpoint reason label for 3.6-era writes (4.3).
        trigger_reason: String,
        /// PEVG score when a TECCS checkpoint fired (4.3).
        pevg_at_checkpoint: Option<f32>,
        /// Frozen-solution detector state at checkpoint time (4.3).
        frozen_solution_detected: bool,
    },
    /// EXECUTE phase ended (3.6). `transition_reason` carries the
    /// session-side `TransitionReason` debug name (that enum lives
    /// in the session crate; the trace layer stays agent-core only).
    ExecuteComplete {
        transition_reason: String,
        nodes_completed: u32,
        nodes_total: u32,
        edited_files: Vec<String>,
        commits: Vec<String>,
        total_turns: u8,
        total_tokens: u32,
    },
    /// VERIFY turn started (3.7).
    VerifyTurnStarted {
        turn_number: u8,
        re_entry_number: u8,
        criteria_to_check: Vec<String>,
    },
    /// DDE criteria evaluated (3.7); string fields carry
    /// CriteriaResult variant names ("Pass"/"Fail"/"NotRequired"/"Partial").
    DdeCheckCompleted {
        entity_edited: String,
        caller_updated: String,
        tests_pass: String,
        lint_pass: String,
        all_nodes_complete: String,
        overall_verdict: String,
    },
    /// task_complete accepted by the VERIFY gate (3.7).
    TaskCompleteAccepted {
        session_id: SessionId,
        summary: String,
        entities_modified: Vec<String>,
        total_tokens: u32,
        total_turns: u32,
        dde_verdict: String,
    },
    /// task_complete rejected by the VERIFY gate (3.7).
    TaskCompleteRejected {
        failing_criteria: Vec<String>,
        re_entry_planned: bool,
        re_entry_number: u8,
    },
    CompactionRan {
        trigger_reason: CompactionTrigger,
        tokens_before: u32,
        tokens_after: u32,
        tokens_saved: u32,
        gist_sizes: HashMap<String, u32>,
    },
    CheckpointSaved {
        checkpoint_number: u32,
        git_commit: String,
        description: String,
        nodes_complete: u32,
        tests_passing: u32,
    },
    ImpossibilityDeclared {
        declaration: ImpossibilityDeclaration,
        turns_spent_before_declaration: u32,
    },
    SessionStarted {
        task_description: String,
        git_branch: String,
        git_commit: String,
        project_root: PathBuf,
        tier1_model: String,
        tier2_model: String,
        tier3_model: String,
        token_budget: u32,
        complexity: Option<TaskComplexity>,
    },
    SessionEnded {
        final_status: SessionStatus,
        verdict: CompletionVerdict,
        total_tokens: u32,
        total_turns: u32,
        wall_time_seconds: u64,
        nodes_completed: u32,
        nodes_total: u32,
    },
    UserOverrideRecorded {
        override_id: Uuid,
        override_type: String,
        check_skipped: String,
        failure_at_time: Option<String>,
        rerun_result: EosbRerunResult,
    },
    EsceClassified {
        esce_layer: EsceLayer,
        confidence: EsceConfidence,
        root_signal: String,
        edit_authorized: bool,
        tool_name: String,
        call_id: Uuid,
    },
    GitOperationPerformed {
        operation: GitOperation,
        gdes_findings: Vec<GdesFinding>,
        commit_hash: Option<String>,
        files_affected: Vec<PathBuf>,
        protected_hunks_excluded: u32,
    },
    ScsgAuditCompleted {
        package_name: String,
        package_version: String,
        ecosystem: String,
        overall_verdict: String,
        gate_verdicts: [String; 5],
        installed_version: Option<String>,
        blocking_reason: Option<String>,
    },
    /// Recorded once per session by the Ollama health check (sub-phase 2.1)
    /// when the check completes without a fatal failure.
    OllamaHealthCheck {
        reachable: bool,
        version: Option<String>,
        model_count: u32,
        generative_model_count: u32,
        embedding_model_count: u32,
        /// `OllamaCapability` variant name, e.g. "FullCapability".
        capability: String,
        /// `OllamaFailureReason` variant name when one applies (warning-class
        /// `VersionTooOld` included); `None` on a clean check.
        failure_reason: Option<String>,
        check_duration_ms: u64,
        /// Placeholder tier picks until hardware-aware selection lands (2.2).
        selected_tier1: Option<String>,
        selected_tier3: Option<String>,
    },
    /// Recorded once per session by tier assignment (sub-phase 2.2), after
    /// the health check passes. Hardware fields are flattened because
    /// agent-core cannot depend on the session crate's `HardwareProfile`.
    TierAssignment {
        tier1_model: String,
        tier2_model: String,
        tier3_model: String,
        reasoning_model: Option<String>,
        /// Embedding selection label ("fastembed (...)" for the fallback).
        embedding_model: String,
        /// Primary inference device label (e.g. "NVIDIA GPU").
        device: String,
        device_vram_mb: u64,
        system_ram_mb: u64,
        gpu_name: Option<String>,
        confidence: String,
        detection_method: String,
        quality: String,
        usable: bool,
        same_model_all_tiers: bool,
        warnings: Vec<String>,
        context_window_tier1: u32,
        context_window_tier3: u32,
    },
    /// One structured-output correction attempt (sub-phase 2.5): error
    /// counts before/after measure whether the model is converging.
    PlanCorrectionAttempt {
        attempt: u32,
        previous_error_count: u32,
        new_error_count: u32,
        errors: Vec<String>,
    },
    /// Terminal structured-output outcome for a PLAN call (2.5).
    PlanPhaseCompleted {
        passed: bool,
        correction_attempts: u32,
        extraction_used: bool,
        node_count: u32,
        complexity: Option<TaskComplexity>,
        report_summary: String,
    },
    /// One embedding batch finished (sub-phase 2.6). Prompt tokens are
    /// session overhead, not per-task budget.
    EmbeddingBatchCompleted {
        batch_size: u32,
        model_name: String,
        prompt_tokens: u32,
        duration_ms: u64,
        entities_per_second: f32,
    },
}

impl TraceEvent {
    /// Short event name for diagnostic logs and payload metadata.
    pub fn event_name(&self) -> &'static str {
        match self {
            TraceEvent::ToolCalled { .. } => "ToolCalled",
            TraceEvent::ToolResultReceived { .. } => "ToolResultReceived",
            TraceEvent::ModelResponseReceived { .. } => "ModelResponseReceived",
            TraceEvent::ModelCallStarted { .. } => "ModelCallStarted",
            TraceEvent::ModelCallCompleted { .. } => "ModelCallCompleted",
            TraceEvent::SimCheckRan { .. } => "SimCheckRan",
            TraceEvent::SimRunCompleted { .. } => "SimRunCompleted",
            TraceEvent::ModelTierEscalation { .. } => "ModelTierEscalation",
            TraceEvent::ContextTrimmed { .. } => "ContextTrimmed",
            TraceEvent::EilFinding { .. } => "EilFinding",
            TraceEvent::BardClassification { .. } => "BardClassification",
            TraceEvent::TigVerdict { .. } => "TigVerdict",
            TraceEvent::EosbEvent { .. } => "EosbEvent",
            TraceEvent::BudgetStateChanged { .. } => "BudgetStateChanged",
            TraceEvent::CircuitBreakerFired { .. } => "CircuitBreakerFired",
            TraceEvent::PhaseTransition { .. } => "PhaseTransition",
            TraceEvent::TurnStarted { .. } => "TurnStarted",
            TraceEvent::OrientTurnStarted { .. } => "OrientTurnStarted",
            TraceEvent::OrientExtractionAttempted { .. } => "OrientExtractionAttempted",
            TraceEvent::OrientComplete { .. } => "OrientComplete",
            TraceEvent::PlanStepStarted { .. } => "PlanStepStarted",
            TraceEvent::PlanAConstraintsExtracted { .. } => "PlanAConstraintsExtracted",
            TraceEvent::PlanBValidationResult { .. } => "PlanBValidationResult",
            TraceEvent::PlanCStructuredOutputResult { .. } => "PlanCStructuredOutputResult",
            TraceEvent::PlanComplete { .. } => "PlanComplete",
            TraceEvent::ExecuteTurnStarted { .. } => "ExecuteTurnStarted",
            TraceEvent::NodeCompletionDetected { .. } => "NodeCompletionDetected",
            TraceEvent::NodeAdvanced { .. } => "NodeAdvanced",
            TraceEvent::Checkpoint { .. } => "Checkpoint",
            TraceEvent::ExecuteComplete { .. } => "ExecuteComplete",
            TraceEvent::VerifyTurnStarted { .. } => "VerifyTurnStarted",
            TraceEvent::DdeCheckCompleted { .. } => "DdeCheckCompleted",
            TraceEvent::TaskCompleteAccepted { .. } => "TaskCompleteAccepted",
            TraceEvent::TaskCompleteRejected { .. } => "TaskCompleteRejected",
            TraceEvent::CompactionRan { .. } => "CompactionRan",
            TraceEvent::CheckpointSaved { .. } => "CheckpointSaved",
            TraceEvent::ImpossibilityDeclared { .. } => "ImpossibilityDeclared",
            TraceEvent::SessionStarted { .. } => "SessionStarted",
            TraceEvent::SessionEnded { .. } => "SessionEnded",
            TraceEvent::UserOverrideRecorded { .. } => "UserOverrideRecorded",
            TraceEvent::EsceClassified { .. } => "EsceClassified",
            TraceEvent::GitOperationPerformed { .. } => "GitOperationPerformed",
            TraceEvent::ScsgAuditCompleted { .. } => "ScsgAuditCompleted",
            TraceEvent::OllamaHealthCheck { .. } => "OllamaHealthCheck",
            TraceEvent::TierAssignment { .. } => "TierAssignment",
            TraceEvent::PlanCorrectionAttempt { .. } => "PlanCorrectionAttempt",
            TraceEvent::PlanPhaseCompleted { .. } => "PlanPhaseCompleted",
            TraceEvent::EmbeddingBatchCompleted { .. } => "EmbeddingBatchCompleted",
        }
    }
}
