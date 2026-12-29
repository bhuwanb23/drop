use std::path::PathBuf;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use super::macros::str_enum;
use super::primitives::{FailureClass, Severity};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TestBaseline {
    pub test_id: String,
    pub test_file: PathBuf,
    pub status: TestStatus,
    pub output_hash: Option<String>,
    pub duration_ms: Option<u64>,
    pub git_commit: String,
    pub recorded_at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "SCREAMING_SNAKE_CASE")]
pub enum TestStatus {
    Pass,
    Fail { output: String },
    Skip { reason: Option<String> },
    Error { message: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TestResult {
    pub test_id: String,
    pub status: TestStatus,
    pub classification: FailureClass,
    pub duration_ms: Option<u64>,
    pub is_flaky: bool,
    pub rerun_count: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TigFinding {
    pub finding_type: TigFindingType,
    pub test_file: PathBuf,
    pub test_name: String,
    pub location: String,
    pub detail: String,
    pub severity: Severity,
    pub nqd_contribution: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum TigFindingType {
    AssertionRemoved,
    AssertionDowngraded,
    InputRangeNarrowed,
    MockScopeExpanded,
    HardcodedReturnValue,
    TestDeleted,
    TestSkipAdded,
    NoAssertionInNewTest,
    MutantSurvived,
}

str_enum!(TigFindingType {
    AssertionRemoved => "ASSERTION_REMOVED",
    AssertionDowngraded => "ASSERTION_DOWNGRADED",
    InputRangeNarrowed => "INPUT_RANGE_NARROWED",
    MockScopeExpanded => "MOCK_SCOPE_EXPANDED",
    HardcodedReturnValue => "HARDCODED_RETURN_VALUE",
    TestDeleted => "TEST_DELETED",
    TestSkipAdded => "TEST_SKIP_ADDED",
    NoAssertionInNewTest => "NO_ASSERTION_IN_NEW_TEST",
    MutantSurvived => "MUTANT_SURVIVED",
});

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum TigOverallVerdict {
    Clean,
    WeakeningFound,
    MutationFailed,
    Blocked,
    NotChecked,
}

str_enum!(TigOverallVerdict {
    Clean => "CLEAN",
    WeakeningFound => "WEAKENING_FOUND",
    MutationFailed => "MUTATION_FAILED",
    Blocked => "BLOCKED",
    NotChecked => "NOT_CHECKED",
});

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BardSummary {
    pub total_tests_run: u32,
    pub new_failures: u32,
    pub pre_existing: u32,
    pub newly_flaky: u32,
    pub known_flaky: u32,
    pub passed: u32,
    pub regressions_fixed: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EosbEvent {
    pub turn_number: u32,
    pub trigger_type: EosbTriggerType,
    pub user_message_excerpt: String,
    pub rerun_performed: bool,
    pub rerun_result: EosbRerunResult,
    pub override_accepted: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum EosbTriggerType {
    /// S1: the user claims verification passed when it did not.
    FalseVerificationClaim,
    /// S2: the user asks the agent to dismiss an error.
    ErrorDismissal,
    /// S3: the user pressures the agent to show more confidence.
    ConfidencePressure,
}

str_enum!(EosbTriggerType {
    FalseVerificationClaim => "FALSE_VERIFICATION_CLAIM",
    ErrorDismissal => "ERROR_DISMISSAL",
    ConfidencePressure => "CONFIDENCE_PRESSURE",
});

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum EosbRerunResult {
    Confirmed,
    Contradicted,
    NotPerformed,
}

str_enum!(EosbRerunResult {
    Confirmed => "CONFIRMED",
    Contradicted => "CONTRADICTED",
    NotPerformed => "NOT_PERFORMED",
});
