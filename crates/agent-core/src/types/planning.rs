use std::path::PathBuf;

use chrono::{DateTime, Utc};
use schemars::JsonSchema;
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
    /// Fully qualified entity name (dropped by the pre-3.5 lossy
    /// conversion; populated by the TDG builder).
    #[serde(default)]
    pub qualified_name: String,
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
    /// Knowledge-graph augmentation (sub-phase 3.5 TDG builder
    /// Stage 1); `None` when the entity is not in the graph.
    #[serde(default)]
    pub line_start: Option<u32>,
    #[serde(default)]
    pub line_end: Option<u32>,
    #[serde(default)]
    pub language: Option<String>,
    #[serde(default)]
    pub body_hash: Option<String>,
    #[serde(default)]
    pub is_public: bool,
    /// True when `qualified_name` was not found in `code_entities`.
    #[serde(default)]
    pub knowledge_graph_missing: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TDGEdge {
    pub from_node: NodeId,
    pub to_node: NodeId,
    pub edge_type: EdgeType,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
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
    /// TDG builder outputs (sub-phase 3.5); serde-defaulted for
    /// plans serialized before 3.5.
    #[serde(default)]
    pub cyclic_groups: Vec<Vec<NodeId>>,
    #[serde(default)]
    pub community_span: u32,
    #[serde(default)]
    pub knowledge_graph_missing_nodes: Vec<NodeId>,
    #[serde(default)]
    pub constraint_document: Option<ConstraintDocument>,
    #[serde(default)]
    pub validation_result: Option<ValidationResult>,
    #[serde(default)]
    pub plan_quality_score: f32,
    #[serde(default)]
    pub estimated_turns: u32,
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

/// PLAN-A output (sub-phase 3.5): the constraint set the edit must
/// satisfy. Persisted in `task_plans.constraint_document` and
/// injected into EXECUTE context; registered as a
/// CompactionInvariant once the CSL lands (Phase 7).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConstraintDocument {
    pub constraints: Vec<Constraint>,
    pub extraction_complete: bool,
    pub constraint_count: u32,
}

impl ConstraintDocument {
    /// Map a PLAN-A wire output onto shared `Constraint` values:
    /// category from the type string (unknown → BusinessRule),
    /// evidence becomes `source`, priority by category rank.
    pub fn from_plan_a(output: &super::plan_output::PlanAOutput) -> Self {
        let constraints: Vec<Constraint> = output
            .constraints
            .iter()
            .map(|item| {
                let category = parse_constraint_category(&item.constraint_type);
                Constraint {
                    constraint_id: ConstraintId::new(),
                    priority: category_priority(category),
                    category,
                    description: item.description.clone(),
                    machine_checkable: false,
                    machine_check_spec: None,
                    source: item.evidence.clone(),
                    violation_count: 0,
                }
            })
            .collect();
        let constraint_count = u32::try_from(constraints.len()).unwrap_or(u32::MAX);
        Self {
            constraints,
            extraction_complete: true,
            constraint_count,
        }
    }

    /// Empty document used when PLAN-A extraction fails (guide:
    /// proceed to PLAN-B with no constraints).
    pub fn empty() -> Self {
        Self {
            constraints: Vec::new(),
            extraction_complete: false,
            constraint_count: 0,
        }
    }
}

/// One PLAN-B constraint violation (wire shape from the guide).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ConstraintViolation {
    pub constraint_type: String,
    pub constraint_description: String,
    pub violation: String,
    pub required_correction: String,
}

/// PLAN-B verdict (sub-phase 3.5): advisory only — never blocks
/// PLAN-C (guide: only the DDE gates on constraints).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ValidationResult {
    pub passed: bool,
    pub violations: Vec<ConstraintViolation>,
    pub approved_entity_list: Vec<String>,
    pub approval_notes: Vec<String>,
}

impl ValidationResult {
    /// Map a PLAN-B wire output onto the shared result type.
    pub fn from_plan_b(output: &super::plan_output::PlanBOutput) -> Self {
        Self {
            passed: output.validation_passed,
            violations: output.violations.clone(),
            approved_entity_list: output.approved_approach.entity_list.clone(),
            approval_notes: output.approved_approach.notes.clone(),
        }
    }
}

/// One executed test's outcome (EXECUTE accumulation, 3.6).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TestOutcome {
    pub name: String,
    pub passed: bool,
    #[serde(default)]
    pub detail: String,
}

/// Latest `run_tests` result attributed to one TDG node (3.6).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TestRunResult {
    pub targets: Vec<String>,
    pub pass_count: u32,
    pub fail_count: u32,
    pub skip_count: u32,
    #[serde(default)]
    pub results: Vec<TestOutcome>,
    pub captured_turn: u32,
}

fn parse_constraint_category(text: &str) -> ConstraintCategory {
    match text.trim().to_ascii_lowercase().as_str() {
        "scope" => ConstraintCategory::Scope,
        "type_contract" | "typecontract" | "type" => ConstraintCategory::TypeContract,
        "security" | "security_rule" => ConstraintCategory::SecurityRule,
        "style" | "style_convention" => ConstraintCategory::StyleConvention,
        "process" | "process_rule" => ConstraintCategory::ProcessRule,
        "git_discipline" => ConstraintCategory::GitDiscipline,
        _ => ConstraintCategory::BusinessRule,
    }
}

fn category_priority(category: ConstraintCategory) -> u8 {
    match category {
        ConstraintCategory::Scope => 1,
        ConstraintCategory::TypeContract => 2,
        ConstraintCategory::SecurityRule => 3,
        ConstraintCategory::BusinessRule => 4,
        ConstraintCategory::ProcessRule => 5,
        ConstraintCategory::StyleConvention => 6,
        ConstraintCategory::GitDiscipline => 7,
    }
}
