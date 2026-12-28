//! Verification checks V6–V11 (sub-phase 1.12 Stage 10):
//! infrastructure/configuration checks — GCD ordering, ReadCache
//! accessibility, schema graph, DFPEP artifacts, cross-component
//! referential consistency, and stage-regression detection.

use super::checks::{check, count};
use super::{regressed_stages, CheckStatus, VerificationCheck};
use agent_core::config::KnowledgeConfig;
use rusqlite::{Connection, OptionalExtension};
use std::collections::HashMap;

/// V6 — GCD configuration ordering (signature < body < file).
pub(super) fn v6_gcd(config: &KnowledgeConfig) -> VerificationCheck {
    let ok = config.gcd_signature_max_tokens < config.gcd_body_max_tokens
        && config.gcd_body_max_tokens < config.gcd_file_max_tokens;
    check(
        "V6",
        "GCD configuration",
        if ok {
            CheckStatus::Pass
        } else {
            CheckStatus::Fail
        },
        format!(
            "sig={} body={} file={}",
            config.gcd_signature_max_tokens, config.gcd_body_max_tokens, config.gcd_file_max_tokens
        ),
        "signature < body < file budgets",
        if ok {
            "GCD token budgets strictly increasing".to_string()
        } else {
            "GCD token budgets out of order — fix [knowledge] gcd_* settings".to_string()
        },
    )
}

/// V7 — ReadCache state (table accessibility in this process;
/// watcher liveness is session-scoped — deviation, see 1.12 doc).
pub(super) fn v7_read_cache(conn: &Connection) -> VerificationCheck {
    let rows = conn
        .query_row("SELECT COUNT(*) FROM read_cache", [], |r| {
            r.get::<_, i64>(0)
        })
        .optional();
    let (status, message) = match rows {
        Ok(Some(n)) => (
            CheckStatus::Pass,
            format!("read_cache accessible ({n} rows); watcher liveness is session-scoped"),
        ),
        _ => (
            CheckStatus::Warn,
            "read_cache table inaccessible".to_string(),
        ),
    };
    check(
        "V7",
        "ReadCache state",
        status,
        "accessible".to_string(),
        "read_cache table present",
        message,
    )
}

/// V8 — schema graph quality (tables composed, FK refs resolved).
pub(super) fn v8_schema(conn: &Connection, schema_table_count: i64) -> VerificationCheck {
    let unresolved_fk = count(
        conn,
        "SELECT COUNT(*) FROM schema_constraints \
         WHERE constraint_type = 'FK' AND ref_table_id IS NULL",
    );
    let migrations = count(conn, "SELECT COUNT(*) FROM schema_migrations");
    let (status, message) = if migrations > 0 && schema_table_count == 0 {
        (
            CheckStatus::Warn,
            format!("{migrations} migrations recorded but 0 schema tables composed"),
        )
    } else if unresolved_fk > 0 {
        (
            CheckStatus::Warn,
            format!("{unresolved_fk} FK constraints with unresolved reference table"),
        )
    } else {
        (
            CheckStatus::Pass,
            format!("{schema_table_count} schema tables, all FK references resolved"),
        )
    };
    check(
        "V8",
        "Schema graph quality",
        status,
        format!("tables={schema_table_count} unresolved_fk={unresolved_fk}"),
        "tables composed, FK refs resolved",
        message,
    )
}

/// V9 — DFPEP configuration (v12 artifacts present).
pub(super) fn v9_dfpep(conn: &Connection) -> VerificationCheck {
    let present: i64 = conn
        .query_row(
            "SELECT (SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'dfpep_cache') \
             + (SELECT COUNT(*) FROM sqlite_master WHERE type = 'index' AND name = 'idx_entity_edges_to_type')",
            [],
            |r| r.get(0),
        )
        .unwrap_or(0);
    let (status, message) = if present == 2 {
        (
            CheckStatus::Pass,
            "dfpep_cache table and idx_entity_edges_to_type present".to_string(),
        )
    } else {
        (
            CheckStatus::Fail,
            "dfpep_cache table and/or idx_entity_edges_to_type missing — schema migration incomplete".to_string(),
        )
    };
    check(
        "V9",
        "DFPEP configuration",
        status,
        format!("artifacts={present}/2"),
        "2",
        message,
    )
}

/// V10 — cross-component referential consistency (orphan edges
/// and embeddings must not reference missing entities).
pub(super) fn v10_consistency(conn: &Connection) -> VerificationCheck {
    let orphan_edges = count(
        conn,
        "SELECT COUNT(*) FROM entity_edges ee \
         LEFT JOIN code_entities ce ON ce.entity_id = ee.from_entity_id \
         WHERE ce.entity_id IS NULL",
    );
    let orphan_emb = count(
        conn,
        "SELECT COUNT(*) FROM entity_embeddings ee \
         LEFT JOIN code_entities ce ON ce.entity_id = ee.entity_id \
         WHERE ce.entity_id IS NULL",
    );
    let (status, message) = if orphan_edges > 0 || orphan_emb > 0 {
        (
            CheckStatus::Fail,
            format!("{orphan_edges} edges and {orphan_emb} embeddings reference missing entities"),
        )
    } else {
        (
            CheckStatus::Pass,
            "all edges and embeddings reference live entities".to_string(),
        )
    };
    check(
        "V10",
        "Cross-component consistency",
        status,
        format!("orphan_edges={orphan_edges} orphan_embeddings={orphan_emb}"),
        "0 orphans",
        message,
    )
}

/// V11 — performance regression vs previous rebuild (>3x rule).
pub(super) fn v11_regression(
    prev_stage_ms: &HashMap<u8, u64>,
    current_stage_ms: &HashMap<u8, u64>,
) -> VerificationCheck {
    let regressed = regressed_stages(prev_stage_ms, current_stage_ms);
    let (status, message) = if prev_stage_ms.is_empty() {
        (
            CheckStatus::Pass,
            "no previous rebuild recorded — no baseline to regress against".to_string(),
        )
    } else if regressed.is_empty() {
        (
            CheckStatus::Pass,
            "no stage more than 3x slower than the previous rebuild".to_string(),
        )
    } else {
        (
            CheckStatus::Warn,
            format!(
                "stages regressed >3x vs previous rebuild: {}",
                regressed
                    .iter()
                    .map(|n| n.to_string())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        )
    };
    check(
        "V11",
        "Performance baselines",
        status,
        format!("regressed={}", regressed.len()),
        "0 stages >3x previous duration",
        message,
    )
}
