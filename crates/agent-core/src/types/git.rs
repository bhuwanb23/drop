use std::path::PathBuf;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::macros::str_enum;
use super::primitives::ChangeType;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommitInfo {
    pub commit_hash: Option<String>,
    pub message: String,
    pub change_type: ChangeType,
    pub scope: String,
    pub files_changed: Vec<PathBuf>,
    pub author_hunks: u32,
    pub protected_hunks_excluded: u32,
    pub gdes_findings: Vec<GdesFinding>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GdesFinding {
    pub rule: GdesRule,
    pub verdict: GdesVerdict,
    pub description: String,
    pub correction_applied: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum GdesRule {
    AtomicScope,
    CommitMessageQuality,
    BranchSafety,
    ProtectedWorkIsolation,
    PrQualityGate,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum GdesVerdict {
    Pass,
    AutoCorrected,
    Warned,
    Blocked,
}

str_enum!(GdesVerdict {
    Pass => "PASS",
    AutoCorrected => "AUTO_CORRECTED",
    Warned => "WARNED",
    Blocked => "BLOCKED",
});

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProtectedHunk {
    pub file_path: PathBuf,
    pub hunk_index: u32,
    pub line_start: u32,
    pub line_end: u32,
    pub content_hash: String,
    pub content_preview: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SamiSafetyCheck {
    /// 1 through 5.
    pub check_number: u8,
    pub check_name: String,
    pub result: SamiCheckResult,
    pub finding: Option<String>,
    pub suggested_fix: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "result", rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SamiCheckResult {
    Pass,
    Warn {
        detail: String,
    },
    Block {
        reason: String,
        required_alternative: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SchemaTable {
    pub table_id: Uuid,
    pub name: String,
    pub schema_name: String,
    pub row_count_estimate: Option<i64>,
    pub has_data: bool,
    pub indexed_at: DateTime<Utc>,
    pub git_commit: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SchemaColumn {
    pub column_id: Uuid,
    pub table_id: Uuid,
    pub name: String,
    pub data_type: String,
    pub nullable: bool,
    pub default_value: Option<String>,
    pub position: u32,
    pub is_primary_key: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SchemaConstraint {
    pub constraint_id: Uuid,
    pub table_id: Uuid,
    pub name: String,
    pub constraint_type: String,
    pub column_ids: Vec<Uuid>,
    pub ref_table_id: Option<Uuid>,
    pub ref_column_ids: Vec<Uuid>,
    pub cascade_delete: Option<String>,
    pub cascade_update: Option<String>,
    pub is_deferrable: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MigrationRecord {
    pub migration_id: Uuid,
    pub file_path: PathBuf,
    pub version_string: String,
    pub version_order: i64,
    pub checksum: String,
    pub applied_at: Option<DateTime<Utc>>,
    pub reversible: bool,
    pub lock_risk: Option<String>,
    pub operations: Vec<serde_json::Value>,
    pub git_commit: String,
}
