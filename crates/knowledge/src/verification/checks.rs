//! Verification checks V1–V5 (sub-phase 1.12 Stage 10): entity
//! extraction, edge resolution, BM25, embeddings, communities.
//! Severities: structural corruption = Fail; legitimately
//! degraded states (no Ollama, stale BM25, …) = Warn.

use super::{CheckStatus, VerificationCheck};
use rusqlite::Connection;
use std::path::Path;

pub(super) fn count(conn: &Connection, sql: &str) -> i64 {
    conn.query_row(sql, [], |r| r.get::<_, i64>(0)).unwrap_or(0)
}

pub(super) fn check(
    id: &str,
    description: &str,
    status: CheckStatus,
    value: String,
    expected: &str,
    message: String,
) -> VerificationCheck {
    VerificationCheck {
        check_id: id.to_string(),
        description: description.to_string(),
        status,
        value: Some(value),
        expected: Some(expected.to_string()),
        message,
    }
}

/// V1 — entity extraction quality.
pub(super) fn v1_entities(conn: &Connection, entity_count: i64) -> VerificationCheck {
    let empty_name = count(conn, "SELECT COUNT(*) FROM code_entities WHERE name = ''");
    let empty_sig = count(
        conn,
        "SELECT COUNT(*) FROM code_entities WHERE signature = ''",
    );
    let bad_lines = count(
        conn,
        "SELECT COUNT(*) FROM code_entities WHERE line_start > line_end",
    );
    let files = count(conn, "SELECT COUNT(DISTINCT file_path) FROM code_entities");
    let (status, message) = if empty_name > 0 || bad_lines > 0 {
        (
            CheckStatus::Fail,
            format!(
                "{empty_name} entities with empty name, {bad_lines} with line_start > line_end — extraction produced malformed entities"
            ),
        )
    } else if entity_count == 0 {
        (CheckStatus::Warn, "no entities indexed".to_string())
    } else if empty_sig > 0 {
        (
            CheckStatus::Warn,
            format!("{empty_sig} entities with empty signature (extractor edge cases)"),
        )
    } else {
        (
            CheckStatus::Pass,
            format!("{entity_count} entities across {files} files, all well-formed"),
        )
    };
    check(
        "V1",
        "Entity extraction quality",
        status,
        format!("entities={entity_count} files={files} empty_name={empty_name} empty_sig={empty_sig} bad_lines={bad_lines}"),
        "no empty names/signatures, line_start <= line_end",
        message,
    )
}

/// V2 — edge resolution quality. Returns the check and the
/// resolution rate (fraction of edges with a resolved target).
pub(super) fn v2_edges(conn: &Connection, edge_count: i64) -> (VerificationCheck, f32) {
    let resolved = count(
        conn,
        "SELECT COUNT(*) FROM entity_edges WHERE to_entity_id IS NOT NULL",
    );
    let resolution_rate: f32 = if edge_count > 0 {
        resolved as f32 / edge_count as f32
    } else {
        1.0
    };
    let self_edges = count(
        conn,
        "SELECT COUNT(*) FROM entity_edges WHERE from_entity_id = to_entity_id AND edge_type != 'Calls'",
    );
    let bad_weight = count(conn, "SELECT COUNT(*) FROM entity_edges WHERE weight <= 0");
    // A handful of self-edges is bare-name resolution ambiguity
    // (a test helper resolving to itself) — degraded, not corrupt.
    // Systematic self-edge rates (>1% of edges, >100) are Fail.
    let systematic_self = self_edges > 100 && (self_edges as f64) > edge_count as f64 * 0.01;
    let (status, message) = if systematic_self || bad_weight > 0 {
        (
            CheckStatus::Fail,
            format!("{self_edges} invalid self-edges, {bad_weight} non-positive weights"),
        )
    } else if self_edges > 0 {
        (
            CheckStatus::Warn,
            format!(
                "{self_edges} self-edges ({:.2}% of edges) — resolution ambiguity artifacts",
                self_edges as f64 * 100.0 / edge_count.max(1) as f64
            ),
        )
    } else if edge_count > 0 && resolution_rate <= 0.5 {
        (
            CheckStatus::Warn,
            format!(
                "resolution rate {:.1}% <= 50% — systematic resolution failure suspected (external imports also count as unresolved)",
                resolution_rate * 100.0
            ),
        )
    } else {
        (
            CheckStatus::Pass,
            format!(
                "{edge_count} edges, resolution rate {:.1}%",
                resolution_rate * 100.0
            ),
        )
    };
    (
        check(
            "V2",
            "Edge resolution quality",
            status,
            format!("{resolution_rate:.3}"),
            "> 0.5",
            message,
        ),
        resolution_rate,
    )
}

/// V3 — BM25 index quality (document count vs entity count).
pub(super) fn v3_bm25(conn: &Connection, root: &Path, entity_count: i64) -> VerificationCheck {
    let dir = root.join(crate::SEARCH_INDEX_REL_PATH);
    let (status, message, docs_value) = if !dir.exists() {
        (
            CheckStatus::Warn,
            "BM25 index directory missing — run agent index rebuild".to_string(),
            "missing".to_string(),
        )
    } else {
        match crate::search::SearchService::open_or_create(&dir, conn) {
            Ok((svc, _)) => {
                let docs = svc.num_docs() as i64;
                if docs == entity_count {
                    (
                        CheckStatus::Pass,
                        format!("BM25 documents match entity count ({docs})"),
                        docs.to_string(),
                    )
                } else {
                    (
                        CheckStatus::Warn,
                        format!(
                            "BM25 document count {docs} != entity count {entity_count} (index is stale or partial)"
                        ),
                        docs.to_string(),
                    )
                }
            }
            Err(e) => (
                CheckStatus::Warn,
                format!("BM25 index could not be opened: {e} — delete {dir:?} and rebuild"),
                "unopenable".to_string(),
            ),
        }
    };
    check(
        "V3",
        "BM25 index quality",
        status,
        docs_value,
        &format!("{entity_count} documents"),
        message,
    )
}

/// V4 — embedding quality (coverage + single model consistency).
pub(super) fn v4_embeddings(
    conn: &Connection,
    entity_count: i64,
    embeddings_skipped: bool,
) -> VerificationCheck {
    let missing = count(
        conn,
        "SELECT COUNT(*) FROM code_entities \
         WHERE entity_id NOT IN (SELECT entity_id FROM entity_embeddings)",
    );
    let models = count(
        conn,
        "SELECT COUNT(DISTINCT model_name) FROM entity_embeddings",
    );
    let (status, message) = if missing == 0 {
        (
            CheckStatus::Pass,
            format!("all {entity_count} entities embedded"),
        )
    } else if embeddings_skipped {
        (
            CheckStatus::Warn,
            format!(
                "{missing} entities without embeddings — skipped by flag/service absence (BM25-only search)"
            ),
        )
    } else {
        (
            CheckStatus::Warn,
            format!(
                "{missing} entities without embeddings — embedding provider unavailable or pass incomplete"
            ),
        )
    };
    let status = if models > 1 && status == CheckStatus::Pass {
        CheckStatus::Warn
    } else {
        status
    };
    let message = if models > 1 {
        format!("{message}; {models} distinct embedding models present (consistency error)")
    } else {
        message
    };
    check(
        "V4",
        "Embedding quality",
        status,
        format!("missing={missing} models={models}"),
        "full coverage, single model",
        message,
    )
}

/// V5 — community detection quality. Returns the check and the
/// modularity Q (summed `modularity_contribution`).
pub(super) fn v5_communities(conn: &Connection, community_count: i64) -> (VerificationCheck, f32) {
    let modularity_q: f32 = conn
        .query_row(
            "SELECT COALESCE(SUM(modularity_contribution), 0) FROM communities",
            [],
            |r| r.get::<_, f64>(0),
        )
        .unwrap_or(0.0) as f32;
    let null_comm = count(
        conn,
        "SELECT COUNT(*) FROM code_entities WHERE community_id IS NULL",
    );
    let (status, message) = if null_comm > 0 {
        (
            CheckStatus::Warn,
            format!("{null_comm} entities without community_id — Louvain did not run or failed"),
        )
    } else if community_count == 0 {
        (
            CheckStatus::Warn,
            "no communities detected (Louvain skipped or failed)".to_string(),
        )
    } else if modularity_q <= 0.0 {
        (
            CheckStatus::Warn,
            format!("modularity Q={modularity_q:.3} <= 0 — degenerate partition"),
        )
    } else {
        (
            CheckStatus::Pass,
            format!("{community_count} communities, Q={modularity_q:.3}"),
        )
    };
    (
        check(
            "V5",
            "Community detection quality",
            status,
            format!("communities={community_count} Q={modularity_q:.3} null={null_comm}"),
            "all entities assigned, Q > 0",
            message,
        ),
        modularity_q,
    )
}
