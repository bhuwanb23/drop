//! Shared data types for all crates.
//!
//! These types carry data only. Behavior lives in the layer that uses them.

mod macros;

pub mod code;
pub mod environment;
pub mod error;
pub mod evidence;
pub mod git;
pub mod ids;
pub mod plan_output;
pub mod planning;
pub mod primitives;
pub mod session;
pub mod tool;
pub mod verification;

#[cfg(test)]
mod tests;

pub use code::{CodeEntity, Community, EntityEdge, MatchReason, SearchResult};
pub use environment::{
    EsceClassification, EsceConfidence, EsceProbeResult, FeasibilityCheck, FeasibilityCheckType,
    FeasibilityPhase, FeasibilityResult, HealthCheckResult, HealthCheckType,
    ImpossibilityDeclaration, ProcessHealthCheck, ProcessLifecycle, ProcessRecord, ProcessStatus,
};
pub use error::AgentError;
pub use evidence::{
    CompletionEvidence, CompletionVerdict, CriteriaResult, DdeCriteria, DomainVerificationResult,
    EditIntegrityResult, UserOverrideSummary, VerificationIntegrityResult, VfepFinding,
    VfepLayerResult, VfepResults, VfepStatus,
};
pub use git::{
    CommitInfo, GdesFinding, GdesRule, GdesVerdict, MigrationRecord, ProtectedHunk,
    SamiCheckResult, SamiSafetyCheck, SchemaColumn, SchemaConstraint, SchemaTable,
};
pub use ids::{ConstraintId, EntityId, NodeId, SessionId, TraceId};
pub use plan_output::{
    check_plan_compatibility, derived_schema, validated_plan_schema, ApprovedApproach,
    PlanAConstraint, PlanAOutput, PlanBOutput, PlanCompat, PlanEdgeType, ValidatedEditPlan,
    ValidatedTDGEdge, ValidatedTDGNode, CURRENT_PLAN_SCHEMA_VERSION,
};
pub use planning::{
    Constraint, ConstraintCategory, ConstraintDocument, ConstraintRef, ConstraintViolation,
    ExtractionStrategy, RiskFlag, RiskFlagType, TDGEdge, TDGNode, TaskPlan, TaskPlanFull,
    TestOutcome, TestRunResult, ValidationResult,
};
pub use primitives::{
    BudgetState, ChangeType, EdgeType, EntityType, EsceLayer, FailureClass, Language, Phase,
    Severity, TaskComplexity,
};
pub use session::{
    BudgetTracker, CircuitBreakerState, CircuitTripState, PhaseState, Session, SessionStatus,
};
pub use tool::{ActionTrace, ActionType, ToolCall, ToolResult};
pub use verification::{
    BardSummary, EosbEvent, EosbRerunResult, EosbTriggerType, TestBaseline, TestResult, TestStatus,
    TigFinding, TigFindingType, TigOverallVerdict,
};
