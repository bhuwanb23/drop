//! Guide tests 13-15 for sub-phase 1.11 (DFPEP): AddEntity,
//! complexity estimation, and the own-codebase acceptance test.
//! Split from dfpep_tests_more.rs for the <=400-line rule.
#![allow(clippy::unwrap_used, clippy::panic)]

use agent_core::db;
use agent_core::types::TaskComplexity;
use knowledge::coordinator::{run_index, IndexMode};
use knowledge::dfpep::{
    dfpep_walk, ChangeIntent, ChangeReason, DFPEPConfig, DFPEPEntity, DFPEPResult, DependencyTier,
};
use rusqlite::Connection;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

static EDGE_SEQ: AtomicUsize = AtomicUsize::new(2000);

struct Fixture {
    _path: std::path::PathBuf,
    conn: Connection,
}

fn fixture() -> Fixture {
    let n = EDGE_SEQ.fetch_add(1, Ordering::SeqCst);
    let path = std::env::temp_dir().join(format!("agent-dfpep-test-{}-{n}.db", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let conn = db::open(&path).unwrap();
    Fixture { _path: path, conn }
}

fn add_entity(
    conn: &Connection,
    id: &str,
    qname: &str,
    entity_type: &str,
    community: i64,
    is_test: bool,
) {
    let name = qname.rsplit("::").next().unwrap_or(qname);
    conn.execute(
        "INSERT INTO code_entities (entity_id, name, qualified_name, entity_type, \
         file_path, line_start, line_end, language, signature, community_id, is_test, \
         is_derived, indexed_at, git_commit) \
         VALUES (?1, ?2, ?3, ?4, ?5, 1, 9, 'rust', ?6, ?7, ?8, 0, 0, 'c1')",
        rusqlite::params![
            id,
            name,
            qname,
            entity_type,
            format!("src/{name}.rs"),
            format!("fn {name}()"),
            community,
            i64::from(is_test)
        ],
    )
    .unwrap();
}

fn add_edge(
    conn: &Connection,
    from_id: &str,
    from_q: &str,
    to_id: Option<&str>,
    to_q: &str,
    edge_type: &str,
    confidence: f64,
) {
    let n = EDGE_SEQ.fetch_add(1, Ordering::SeqCst);
    conn.execute(
        "INSERT INTO entity_edges VALUES (?1, ?2, ?3, ?4, ?5, ?6, 1.0, ?7, 'c1')",
        rusqlite::params![
            format!("edge-{n}"),
            from_id,
            to_id,
            from_q,
            to_q,
            edge_type,
            confidence
        ],
    )
    .unwrap();
}

fn walk(fx: &Fixture, ids: &[&str], intent: ChangeIntent) -> DFPEPResult {
    let owned: Vec<String> = ids.iter().map(|s| s.to_string()).collect();
    dfpep_walk(&fx.conn, &owned, &[intent], "c1", &DFPEPConfig::default()).unwrap()
}

fn find<'a>(res: &'a DFPEPResult, id: &str) -> &'a DFPEPEntity {
    res.dependency_set
        .iter()
        .find(|e| e.entity_id == id)
        .unwrap_or_else(|| panic!("entity {id} missing from DFPEP result"))
}

/// Guide test 13 — AddEntity returns only the primary.
#[test]
fn test13_add_entity_primary_only() {
    let fx = fixture();
    add_entity(
        &fx.conn,
        "new1",
        "auth::refresh_token",
        "Function",
        1,
        false,
    );
    add_entity(&fx.conn, "a", "api::authenticate", "Function", 1, false);
    add_edge(
        &fx.conn,
        "a",
        "api::authenticate",
        Some("new1"),
        "auth::refresh_token",
        "Calls",
        1.0,
    );

    let res = walk(&fx, &["new1"], ChangeIntent::AddEntity);
    assert_eq!(res.dependency_set.len(), 1);
    assert_eq!(res.dependency_set[0].entity_id, "new1");
    assert_eq!(res.parallel_groups, vec![vec![0]]);
    assert_eq!(res.estimated_complexity, TaskComplexity::Simple);
}

/// Guide test 14 — complexity estimation buckets.
#[test]
fn test14_complexity_estimation() {
    // Simple: 2 entities, 1 community.
    let fx = fixture();
    add_entity(&fx.conn, "p", "m::p", "Function", 1, false);
    add_entity(&fx.conn, "c", "m::c", "Function", 1, false);
    add_edge(&fx.conn, "c", "m::c", Some("p"), "m::p", "Calls", 1.0);
    let res = walk(&fx, &["p"], ChangeIntent::SignatureChange);
    assert_eq!(res.estimated_complexity, TaskComplexity::Simple);

    // Moderate: 5 entities, 2 communities.
    let fx = fixture();
    add_entity(&fx.conn, "p", "m::p", "Function", 1, false);
    for (id, comm) in [("a", 1), ("b", 1), ("c", 2), ("d", 2)] {
        add_entity(&fx.conn, id, &format!("m::{id}"), "Function", comm, false);
        add_edge(
            &fx.conn,
            id,
            &format!("m::{id}"),
            Some("p"),
            "m::p",
            "Calls",
            1.0,
        );
    }
    let res = walk(&fx, &["p"], ChangeIntent::SignatureChange);
    assert_eq!(res.dependency_set.len(), 5);
    assert_eq!(res.estimated_complexity, TaskComplexity::Moderate);
    assert_eq!(res.estimated_token_budget, 35_000);

    // Complex: 12 entities, 3 communities.
    let fx = fixture();
    add_entity(&fx.conn, "p", "m::p", "Function", 1, false);
    let comms = [1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3];
    for (i, comm) in comms.iter().enumerate() {
        let id = format!("c{i}");
        add_entity(&fx.conn, &id, &format!("m::c{i}"), "Function", *comm, false);
        add_edge(
            &fx.conn,
            &id,
            &format!("m::c{i}"),
            Some("p"),
            "m::p",
            "Calls",
            1.0,
        );
    }
    let res = walk(&fx, &["p"], ChangeIntent::SignatureChange);
    assert_eq!(res.dependency_set.len(), 12);
    assert_eq!(res.estimated_complexity, TaskComplexity::Complex);
}

/// Guide test 15 — DFPEP on this agent's own codebase.
/// Deviation (documented): every real `tracer.record(...)` call
/// site today is in test files, so Tracer::record's covering
/// tests are Tier B — there are no production callers to be
/// Tier A. The Tier A assertion runs against the busiest callee
/// in the same real graph instead. Indexes the agent-core subset
/// (full-workspace indexing makes `record` ambiguous across
/// three entities and the resolver drops those edges).
#[test]
fn test15_dfpep_on_own_codebase() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../agent-core")
        .canonicalize()
        .unwrap();
    let db_path = std::env::temp_dir().join(format!("agent-dfpep-t15-{}.db", std::process::id()));
    let _ = std::fs::remove_file(&db_path);
    run_index(
        &root,
        db::open(&db_path).unwrap(),
        IndexMode::Full,
        0,
        &[],
        None,
        Some(1.0),
        true,
        &agent_core::config::KnowledgeConfig::default(),
        Arc::new(|_| {}),
    )
    .unwrap();
    let conn = db::open(&db_path).unwrap();
    let tracer_id: String = conn
        .query_row(
            "SELECT entity_id FROM code_entities \
             WHERE qualified_name LIKE '%Tracer%' AND name LIKE 'record%' \
             ORDER BY length(qualified_name) LIMIT 1",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let start = Instant::now();
    let res = dfpep_walk(
        &conn,
        std::slice::from_ref(&tracer_id),
        &[ChangeIntent::SignatureChange],
        "test",
        &DFPEPConfig::default(),
    )
    .unwrap();
    let elapsed = start.elapsed();
    assert!(
        elapsed < Duration::from_millis(500),
        "own-codebase DFPEP over budget: {elapsed:?}"
    );
    assert_eq!(
        find(&res, &tracer_id).change_reason,
        ChangeReason::PrimaryTarget
    );
    assert!(
        res.dependency_set.iter().any(|e| {
            e.dependency_tier == DependencyTier::B && e.change_reason == ChangeReason::TestUpdate
        }),
        "covering tests of Tracer::record appear as Tier B"
    );
    // Guide intent, part 2: a well-connected callee in the same
    // real graph yields Tier A callers within budget.
    let busy_id: String = conn
        .query_row(
            "SELECT to_entity_id FROM entity_edges \
             WHERE edge_type = 'Calls' AND to_entity_id IS NOT NULL \
             GROUP BY to_entity_id ORDER BY COUNT(*) DESC LIMIT 1",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let start = Instant::now();
    let res = dfpep_walk(
        &conn,
        std::slice::from_ref(&busy_id),
        &[ChangeIntent::SignatureChange],
        "test",
        &DFPEPConfig::default(),
    )
    .unwrap();
    assert!(
        start.elapsed() < Duration::from_millis(500),
        "busiest-callee DFPEP over budget: {:?}",
        start.elapsed()
    );
    assert!(
        res.dependency_set
            .iter()
            .any(|e| e.dependency_tier == DependencyTier::A && e.entity_id != busy_id),
        "real callers must appear as Tier A"
    );
}
