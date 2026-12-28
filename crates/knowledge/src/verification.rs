//! Stage-10 verification pass + Stage-11 rebuild metadata
//! (sub-phase 1.12): eleven checks (V1-V11) auditing every Phase 1
//! component's output, and the `_schema_meta.index_metadata`
//! record written after every pipeline run. Per-check
//! implementations live in `verification::checks` (V1–V5) and
//! `verification::infra_checks` (V6–V11).

mod checks;
mod infra_checks;

use agent_core::config::KnowledgeConfig;
use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum VerificationStatus {
    Pass,
    PassWithWarnings,
    Fail,
}

impl VerificationStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            VerificationStatus::Pass => "Pass",
            VerificationStatus::PassWithWarnings => "PassWithWarnings",
            VerificationStatus::Fail => "Fail",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum CheckStatus {
    Pass,
    Warn,
    Fail,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VerificationCheck {
    pub check_id: String,
    pub description: String,
    pub status: CheckStatus,
    pub value: Option<String>,
    pub expected: Option<String>,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VerificationReport {
    /// Unix seconds (guide's DateTime<Utc> serialized at the edge).
    pub timestamp: i64,
    pub git_commit: String,
    pub checks: Vec<VerificationCheck>,
    pub total_checks: u32,
    pub passed: u32,
    pub warnings: u32,
    pub failed: u32,
    pub entity_count: u32,
    pub edge_count: u32,
    pub community_count: u32,
    pub embedding_count: u32,
    pub schema_table_count: u32,
    pub resolution_rate: f32,
    pub modularity_q: f32,
    pub overall_status: VerificationStatus,
}

/// The Stage-11 record persisted in `_schema_meta.index_metadata`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RebuildMetadata {
    pub timestamp: String,
    pub git_commit: String,
    pub mode: String,
    pub total_duration_ms: u64,
    /// `"1_git_state" -> duration_ms` style keys (guide shape).
    pub stages: HashMap<String, u64>,
    pub entity_count: u32,
    pub edge_count: u32,
    pub community_count: u32,
    pub embedding_count: u32,
    pub schema_table_count: u32,
    pub files_indexed: u32,
    pub files_changed_incremental: Option<u32>,
    pub verification_status: String,
    pub verification_passed: u32,
    pub verification_warnings: u32,
    pub verification_failed: u32,
}

pub fn read_metadata(conn: &Connection) -> Option<RebuildMetadata> {
    let text: String = conn
        .query_row(
            "SELECT index_metadata FROM _schema_meta WHERE id = 1",
            [],
            |r| r.get::<_, Option<String>>(0),
        )
        .optional()
        .ok()
        .flatten()
        .flatten()?;
    serde_json::from_str(&text).ok()
}

pub fn write_metadata(conn: &Connection, meta: &RebuildMetadata) -> Result<(), rusqlite::Error> {
    let text = serde_json::to_string(meta).unwrap_or_else(|_| "{}".to_string());
    conn.execute(
        "UPDATE _schema_meta SET index_metadata = ?1 WHERE id = 1",
        [text],
    )?;
    Ok(())
}

/// Previous run's per-stage durations keyed by stage number
/// (numeric prefix of each `"N_slug"` metadata key).
pub fn prev_stage_durations(meta: &RebuildMetadata) -> HashMap<u8, u64> {
    let mut out = HashMap::new();
    for (key, ms) in &meta.stages {
        let num: String = key.chars().take_while(|c| c.is_ascii_digit()).collect();
        if let Ok(n) = num.parse::<u8>() {
            out.insert(n, *ms);
        }
    }
    out
}

/// Stage numbers whose duration regressed >3x vs the previous run.
pub fn regressed_stages(prev: &HashMap<u8, u64>, current: &HashMap<u8, u64>) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::new();
    for (stage, ms) in current {
        if prev.get(stage).is_some_and(|p| *p > 0 && *ms > 3 * *p) {
            out.push(*stage);
        }
    }
    out.sort_unstable();
    out
}

/// Run the eleven-check verification pass. Never fails hard:
/// every query tolerates missing/partial state (reported, not
/// propagated). `current_stage_ms` feeds the V11 regression check.
pub fn run_verification(
    conn: &Connection,
    root: &Path,
    config: &KnowledgeConfig,
    git_commit: &str,
    embeddings_skipped: bool,
    prev_stage_ms: &HashMap<u8, u64>,
    current_stage_ms: &HashMap<u8, u64>,
) -> VerificationReport {
    let entity_count = checks::count(conn, "SELECT COUNT(*) FROM code_entities");
    let edge_count = checks::count(conn, "SELECT COUNT(*) FROM entity_edges");
    let embedding_count = checks::count(conn, "SELECT COUNT(*) FROM entity_embeddings");
    let schema_table_count = checks::count(conn, "SELECT COUNT(*) FROM schema_tables");
    let community_count = checks::count(conn, "SELECT COUNT(*) FROM communities");

    let (v2, resolution_rate) = checks::v2_edges(conn, edge_count);
    let (v5, modularity_q) = checks::v5_communities(conn, community_count);
    let all_checks: Vec<VerificationCheck> = vec![
        checks::v1_entities(conn, entity_count),
        v2,
        checks::v3_bm25(conn, root, entity_count),
        checks::v4_embeddings(conn, entity_count, embeddings_skipped),
        v5,
        infra_checks::v6_gcd(config),
        infra_checks::v7_read_cache(conn),
        infra_checks::v8_schema(conn, schema_table_count),
        infra_checks::v9_dfpep(conn),
        infra_checks::v10_consistency(conn),
        infra_checks::v11_regression(prev_stage_ms, current_stage_ms),
    ];

    let passed = all_checks
        .iter()
        .filter(|c| c.status == CheckStatus::Pass)
        .count() as u32;
    let warnings = all_checks
        .iter()
        .filter(|c| c.status == CheckStatus::Warn)
        .count() as u32;
    let failed = all_checks
        .iter()
        .filter(|c| c.status == CheckStatus::Fail)
        .count() as u32;
    let overall_status = if failed > 0 {
        VerificationStatus::Fail
    } else if warnings > 0 {
        VerificationStatus::PassWithWarnings
    } else {
        VerificationStatus::Pass
    };
    VerificationReport {
        timestamp: chrono::Utc::now().timestamp(),
        git_commit: git_commit.to_string(),
        total_checks: all_checks.len() as u32,
        passed,
        warnings,
        failed,
        entity_count: entity_count.max(0) as u32,
        edge_count: edge_count.max(0) as u32,
        community_count: community_count.max(0) as u32,
        embedding_count: embedding_count.max(0) as u32,
        schema_table_count: schema_table_count.max(0) as u32,
        resolution_rate,
        modularity_q,
        overall_status,
        checks: all_checks,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn regression_detector_flags_only_3x() {
        let prev: HashMap<u8, u64> = HashMap::from([(4, 100), (7, 1000), (9, 50)]);
        let current: HashMap<u8, u64> = HashMap::from([(4, 250), (7, 3001), (9, 60), (10, 5)]);
        assert_eq!(regressed_stages(&prev, &current), vec![7]);
        assert!(regressed_stages(&HashMap::new(), &current).is_empty());
    }
}
