use std::path::PathBuf;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::ids::SessionId;
use super::macros::str_enum;
use super::primitives::{FailureClass, Severity};
use super::verification::{
    BardSummary, EosbEvent, EosbRerunResult, EosbTriggerType, TigFinding, TigOverallVerdict,
};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CompletionEvidence {
    pub task_id: Uuid,
    pub session_id: SessionId,
    pub completed_at: DateTime<Utc>,
    pub total_tokens_used: u32,
    pub total_turns: u32,
    pub wall_time_seconds: u64,
    pub dde_criteria: DdeCriteria,
    pub vfep_results: VfepResults,
    pub verification_integrity: VerificationIntegrityResult,
    pub edit_integrity: EditIntegrityResult,
    pub domain_verification: Option<DomainVerificationResult>,
    pub user_overrides: Vec<UserOverrideSummary>,
    pub entities_modified: Vec<String>,
    pub files_modified: Vec<PathBuf>,
    pub summary: String,
    pub verdict: CompletionVerdict,
    pub blocking_reasons: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DdeCriteria {
    pub entity_edited: CriteriaResult,
    pub caller_updated: CriteriaResult,
    pub tests_pass: CriteriaResult,
    pub lint_pass: CriteriaResult,
    /// 3.6 criterion retained in 3.7 as a fifth DDE field.
    pub all_nodes_complete: CriteriaResult,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CriteriaResult {
    Pass,
    Fail {
        reason: String,
    },
    NotRequired {
        justification: String,
    },
    Partial {
        passing: Vec<String>,
        failing: Vec<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VfepResults {
    pub l1_syntax_lint: VfepLayerResult,
    pub l2_existing_tests: VfepLayerResult,
    pub l2_5_business: VfepLayerResult,
    pub l3_typecheck: VfepLayerResult,
    pub l4_generated_tests: Option<VfepLayerResult>,
    pub l5_full_suite: VfepLayerResult,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VfepLayerResult {
    pub layer: u8,
    pub status: VfepStatus,
    pub tests_run: u32,
    pub tests_passed: u32,
    pub tests_failed: u32,
    pub duration_ms: u64,
    pub findings: Vec<VfepFinding>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum VfepStatus {
    Pass,
    Fail,
    Skipped,
    NotApplicable,
    NotChecked,
}

str_enum!(VfepStatus {
    Pass => "PASS",
    Fail => "FAIL",
    Skipped => "SKIPPED",
    NotApplicable => "NOT_APPLICABLE",
    NotChecked => "NOT_CHECKED",
});

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VfepFinding {
    pub severity: Severity,
    pub layer: u8,
    pub description: String,
    pub location: Option<String>,
    pub test_id: Option<String>,
    pub classification: Option<FailureClass>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VerificationIntegrityResult {
    pub tig_verdict: TigOverallVerdict,
    pub tig_findings: Vec<TigFinding>,
    pub bard_summary: BardSummary,
    pub eosb_events: Vec<EosbEvent>,
    /// 0.0 to 1.0 when new tests were generated and mutation-tested.
    pub mutation_score: Option<f32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EditIntegrityResult {
    pub total_edits: u32,
    pub successful_edits: u32,
    pub fuzzy_matched_edits: u32,
    pub placeholder_found: bool,
    pub style_violations: u32,
    pub derived_file_blocks: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DomainVerificationResult {
    pub visual: Option<serde_json::Value>,
    pub concurrency: Option<serde_json::Value>,
    pub supply_chain: Option<serde_json::Value>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UserOverrideSummary {
    pub turn_number: u32,
    pub trigger_type: EosbTriggerType,
    pub claimed_check: String,
    pub rerun_result: EosbRerunResult,
    pub override_accepted: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CompletionVerdict {
    Complete,
    Blocked,
    PartialComplete,
}

str_enum!(CompletionVerdict {
    Complete => "COMPLETE",
    Blocked => "BLOCKED",
    PartialComplete => "PARTIAL_COMPLETE",
});
