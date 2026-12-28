use std::path::PathBuf;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::ids::{ConstraintId, NodeId, SessionId};
use super::macros::str_enum;
use super::primitives::{ChangeType, EdgeType, TaskComplexity};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskPlan {
    pub plan_id: Uuid,
    pub session_id: SessionId,
    pub created_at: DateTime<Utc>,
    pub raw_task: String,
    pub target_entities: Vec<String>,
    pub dependency_entities: Vec<String>,
    pub test_entities: Vec<String>,
    pub risk_flags: Vec<RiskFlag>,
    pub estimated_complexity: TaskComplexity,
    pub has_database_changes: bool,
    pub has_concurrent_code: bool,
    pub has_ui_changes: bool,
    pub ambiguities: Vec<String>,
    /// Which extraction strategy produced this plan (sub-phase 3.4).
    /// Defaults to Heuristic for plans serialized before 3.4.
    #[serde(default)]
    pub extraction_strategy: ExtractionStrategy,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RiskFlag {
    pub flag_type: RiskFlagType,
    pub description: String,
    pub affected_entities: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum RiskFlagType {
    BreakingChange,
    DatabaseMutation,
    ConcurrencyTouched,
    CrossCommunity,
    NoTestCoverage,
    DerivedFile,
    EntityNotFound,
}

str_enum!(RiskFlagType {
    BreakingChange => "BREAKING_CHANGE",
    DatabaseMutation => "DATABASE_MUTATION",
    ConcurrencyTouched => "CONCURRENCY_TOUCHED",
    CrossCommunity => "CROSS_COMMUNITY",
    NoTestCoverage => "NO_TEST_COVERAGE",
    DerivedFile => "DERIVED_FILE",
    EntityNotFound => "ENTITY_NOT_FOUND",
});

/// Which extraction strategy produced a `TaskPlan` in ORIENT
/// (sub-phase 3.4). PLAN uses this to calibrate trust in the plan.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ExtractionStrategy {
    JsonBlock,
    InlineJson,
    #[default]
    Heuristic,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TDGNode {
    pub node_id: NodeId,
    pub entity_name: String,
    pub file_path: PathBuf,
    pub change_type: ChangeType,
    pub change_description: String,
    pub covering_tests: Vec<String>,
    pub constraints: Vec<ConstraintRef>,
    pub community_id: u32,
    pub estimated_complexity_score: u8,
    pub is_database_entity: bool,
    pub is_test_entity: bool,
    pub is_derived_entity: bool,
    pub must_edit: bool,
    pub done: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TDGEdge {
    pub from_node: NodeId,
    pub to_node: NodeId,
    pub edge_type: EdgeType,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskPlanFull {
    pub task_plan: TaskPlan,
    pub nodes: Vec<TDGNode>,
    pub edges: Vec<TDGEdge>,
    pub parallel_groups: Vec<Vec<NodeId>>,
    pub critical_path: Vec<NodeId>,
    pub topological_order: Vec<NodeId>,
    pub multi_agent_viable: bool,
    pub complexity: TaskComplexity,
    pub token_budget: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Constraint {
    pub constraint_id: ConstraintId,
    /// 1 = user_explicit, 2 = ..., 3 = config_default. Lower is higher priority.
    pub priority: u8,
    pub category: ConstraintCategory,
    pub description: String,
    pub machine_checkable: bool,
    pub machine_check_spec: Option<String>,
    pub source: String,
    pub violation_count: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ConstraintCategory {
    Scope,
    GitDiscipline,
    BusinessRule,
    TypeContract,
    StyleConvention,
    ProcessRule,
    SecurityRule,
}

str_enum!(ConstraintCategory {
    Scope => "SCOPE",
    GitDiscipline => "GIT_DISCIPLINE",
    BusinessRule => "BUSINESS_RULE",
    TypeContract => "TYPE_CONTRACT",
    StyleConvention => "STYLE_CONVENTION",
    ProcessRule => "PROCESS_RULE",
    SecurityRule => "SECURITY_RULE",
});

/// Lightweight pointer used in `TDGNode.constraints`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConstraintRef {
    pub constraint_id: ConstraintId,
    pub summary: String,
}
