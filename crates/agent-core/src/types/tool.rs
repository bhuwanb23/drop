use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::ids::{SessionId, TraceId};
use super::macros::str_enum;
use super::primitives::{EsceLayer, Phase};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolCall {
    pub call_id: Uuid,
    pub session_id: SessionId,
    pub turn_number: u32,
    pub tool_name: String,
    pub parameters: serde_json::Value,
    pub requested_at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolResult {
    pub call_id: Uuid,
    pub tool_name: String,
    pub trl_stage_reached: u8,
    pub success: bool,
    pub output: serde_json::Value,
    pub error: Option<String>,
    pub evidence_hash: String,
    pub esce_layer: Option<EsceLayer>,
    pub duration_ms: u64,
    pub cache_hit: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ActionType {
    ToolCall,
    ToolResult,
    ModelResponse,
    SimCheck,
    SimRunCompleted,
    /// FLAE retry-rule model tier escalation (4.4).
    ModelTierEscalation,
    /// Layer-3 plan-anchor history trim (4.5).
    ContextTrimmed,
    EilFinding,
    VisFinding,
    BudgetEvent,
    PhaseTransition,
    Compaction,
    Checkpoint,
    ImpossibilityDeclaration,
    UserOverride,
    SessionStart,
    SessionEnd,
    OllamaHealthCheck,
    TierAssignment,
    ModelCallStarted,
    ModelCallCompleted,
    PlanCorrectionAttempt,
    PlanPhaseCompleted,
    EmbeddingBatchCompleted,
    TurnStarted,
    OrientTurnStarted,
    OrientExtractionAttempted,
    OrientComplete,
    PlanStepStarted,
    PlanAConstraintsExtracted,
    PlanBValidationResult,
    PlanCStructuredOutputResult,
    PlanComplete,
    ExecuteTurnStarted,
    NodeCompletionDetected,
    NodeAdvanced,
    ExecuteComplete,
    VerifyTurnStarted,
    DdeCheckCompleted,
    TaskCompleteAccepted,
    TaskCompleteRejected,
}

str_enum!(ActionType {
    ToolCall => "TOOL_CALL",
    ToolResult => "TOOL_RESULT",
    ModelResponse => "MODEL_RESPONSE",
    SimCheck => "SIM_CHECK",
    SimRunCompleted => "SIM_RUN_COMPLETED",
    ModelTierEscalation => "MODEL_TIER_ESCALATION",
    ContextTrimmed => "CONTEXT_TRIMMED",
    EilFinding => "EIL_FINDING",
    VisFinding => "VIS_FINDING",
    BudgetEvent => "BUDGET_EVENT",
    PhaseTransition => "PHASE_TRANSITION",
    Compaction => "COMPACTION",
    Checkpoint => "CHECKPOINT",
    ImpossibilityDeclaration => "IMPOSSIBILITY_DECLARATION",
    UserOverride => "USER_OVERRIDE",
    SessionStart => "SESSION_START",
    SessionEnd => "SESSION_END",
    OllamaHealthCheck => "OLLAMA_HEALTH_CHECK",
    TierAssignment => "TIER_ASSIGNMENT",
    ModelCallStarted => "MODEL_CALL_STARTED",
    ModelCallCompleted => "MODEL_CALL_COMPLETED",
    PlanCorrectionAttempt => "PLAN_CORRECTION_ATTEMPT",
    PlanPhaseCompleted => "PLAN_PHASE_COMPLETED",
    EmbeddingBatchCompleted => "EMBEDDING_BATCH_COMPLETED",
    TurnStarted => "TURN_STARTED",
    OrientTurnStarted => "ORIENT_TURN_STARTED",
    OrientExtractionAttempted => "ORIENT_EXTRACTION_ATTEMPTED",
    OrientComplete => "ORIENT_COMPLETE",
    PlanStepStarted => "PLAN_STEP_STARTED",
    PlanAConstraintsExtracted => "PLAN_A_CONSTRAINTS_EXTRACTED",
    PlanBValidationResult => "PLAN_B_VALIDATION_RESULT",
    PlanCStructuredOutputResult => "PLAN_C_STRUCTURED_OUTPUT_RESULT",
    PlanComplete => "PLAN_COMPLETE",
    ExecuteTurnStarted => "EXECUTE_TURN_STARTED",
    NodeCompletionDetected => "NODE_COMPLETION_DETECTED",
    NodeAdvanced => "NODE_ADVANCED",
    ExecuteComplete => "EXECUTE_COMPLETE",
    VerifyTurnStarted => "VERIFY_TURN_STARTED",
    DdeCheckCompleted => "DDE_CHECK_COMPLETED",
    TaskCompleteAccepted => "TASK_COMPLETE_ACCEPTED",
    TaskCompleteRejected => "TASK_COMPLETE_REJECTED",
});

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ActionTrace {
    pub trace_id: TraceId,
    pub session_id: SessionId,
    pub turn_number: u32,
    pub phase: Phase,
    pub action_type: ActionType,
    pub tool_name: Option<String>,
    pub tool_call_id: Option<Uuid>,
    pub payload: serde_json::Value,
    pub evidence_hash: Option<String>,
    pub esce_layer: Option<EsceLayer>,
    pub pevg_score: Option<f32>,
    pub forward_signals: u32,
    pub backward_signals: u32,
    pub tokens_this_turn: u32,
    pub duration_ms: u64,
    pub created_at: DateTime<Utc>,
    pub notes: Option<String>,
}
