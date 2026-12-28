//! Sub-phase 1.7 integration tests: DB-backed detection writeback
//! (guides 2, 6, 7) and the run_index coordinator lifecycle (guide 13).

#![allow(clippy::unwrap_used, clippy::panic)]

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use agent_core::db;
use knowledge::coordinator::{run_index, IndexMode};
use knowledge::louvain::run_detection;

fn temp_project(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "knowledge-louvain-{tag}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(dir.join(".git")).unwrap();
    fs::write(dir.join(".git/config"), "").unwrap();
    dir
}

fn write(root: &Path, rel: &str, content: &str) {
    let path = root.join(rel);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, content).unwrap();
}

fn insert_entity(conn: &rusqlite::Connection, entity_id: &str, qname: &str) {
    let name = qname.rsplit("::").next().unwrap_or(qname);
    conn.execute(
        "INSERT INTO code_entities (entity_id, name, qualified_name, entity_type,
             file_path, line_start, line_end, language, signature, body_hash,
             indexed_at, git_commit)
         VALUES (?1, ?2, ?3, 'Function', 'src/lib.rs', 1, 9, 'rust', 'fn x()', ?4, 0, 'test')",
        rusqlite::params![entity_id, name, qname, entity_id],
    )
    .unwrap();
}

fn insert_edge(
    conn: &rusqlite::Connection,
    from_id: &str,
    to_id: &str,
    from_qname: &str,
    to_qname: &str,
    edge_type: &str,
    weight: f64,
) {
    conn.execute(
        "INSERT INTO entity_edges (from_entity_id, to_entity_id, from_qualified_name,
             to_qualified_name, edge_type, weight, git_commit)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'test')",
        rusqlite::params![from_id, to_id, from_qname, to_qname, edge_type, weight],
    )
    .unwrap();
}

fn community_of(conn: &rusqlite::Connection, entity_id: &str) -> Option<i64> {
    conn.query_row(
        "SELECT community_id FROM code_entities WHERE entity_id = ?1",
        [entity_id],
        |r| r.get(0),
    )
    .unwrap()
}

/// Guide 2: edge-less entities are all isolated (community 0) and the
/// communities table carries the "isolated" row with the full count.
#[test]
fn guide2_edgeless_entities_all_isolated() {
    let dir = temp_project("guide2");
    let conn = db::open(&dir.join("index.db")).unwrap();
    insert_entity(&conn, "e1", "m::a");
    insert_entity(&conn, "e2", "m::b");
    insert_entity(&conn, "e3", "m::c");

    let stats = run_detection(&conn, 1.0, "test").unwrap();
    assert_eq!(stats.communities, 0);
    assert_eq!(stats.isolated_entities, 3);
    for id in ["e1", "e2", "e3"] {
        assert_eq!(community_of(&conn, id), Some(0), "{id} must be isolated");
    }
    let (name, count): (String, i64) = conn
        .query_row(
            "SELECT name, entity_count FROM communities WHERE community_id = 0",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(name, "isolated");
    assert_eq!(count, 3);
}

/// Guide 6: an Implements pair (multiplier ×2.0) groups into one
/// community; a Tests edge (×0.3 → 0.18) does not pull its target away
/// from a strongly Calls-linked cluster.
#[test]
fn guide6_edge_type_multipliers() {
    let dir = temp_project("guide6");
    let conn = db::open(&dir.join("index.db")).unwrap();
    // Cluster ids sort first (a1..a3) so the strong triangle forms
    // before c/d attach in ascending-index local moving order.
    for (id, q) in [
        ("ia", "svc::TraitA"),
        ("ib", "svc::ImplA"),
        ("a1", "core::x"),
        ("a2", "core::y"),
        ("a3", "core::z"),
        ("c", "core::c"),
        ("d", "core::d"),
    ] {
        insert_entity(&conn, id, q);
    }
    insert_edge(
        &conn,
        "ib",
        "ia",
        "svc::ImplA",
        "svc::TraitA",
        "Implements",
        2.0,
    );
    for (a, b, aq, bq) in [
        ("a1", "a2", "core::x", "core::y"),
        ("a1", "a3", "core::x", "core::z"),
        ("a2", "a3", "core::y", "core::z"),
    ] {
        // Strong triangle (×1.5 → 6.0/edge).
        insert_edge(&conn, a, b, aq, bq, "Calls", 4.0);
    }
    // c/d attach via a2 (not a1): with per-component m, a1's weak ties
    // would otherwise beat its triangle ties and split the cluster.
    insert_edge(&conn, "c", "a2", "core::c", "core::y", "Calls", 2.0);
    insert_edge(&conn, "d", "c", "core::d", "core::c", "Tests", 0.6);
    insert_edge(&conn, "d", "a2", "core::d", "core::y", "Calls", 2.0);

    let stats = run_detection(&conn, 1.0, "test").unwrap();
    assert_eq!(stats.skipped_edges, 0);
    let impl_comm = community_of(&conn, "ia");
    assert_ne!(impl_comm, Some(0));
    assert_eq!(community_of(&conn, "ib"), impl_comm);
    let cluster = community_of(&conn, "a1");
    assert_ne!(cluster, Some(0));
    assert_ne!(cluster, impl_comm);
    for id in ["a2", "a3", "c", "d"] {
        assert_eq!(community_of(&conn, id), cluster, "{id} in core cluster");
    }
}

/// Guide 7: a self-loop edge is excluded; the entity is still assigned
/// through its real edges.
#[test]
fn guide7_self_loop_excluded() {
    let dir = temp_project("guide7");
    let conn = db::open(&dir.join("index.db")).unwrap();
    insert_entity(&conn, "a", "m::a");
    insert_entity(&conn, "b", "m::b");
    insert_edge(&conn, "a", "a", "m::a", "m::a", "Calls", 5.0);
    insert_edge(&conn, "a", "b", "m::a", "m::b", "Calls", 1.0);

    let stats = run_detection(&conn, 1.0, "test").unwrap();
    assert_eq!(stats.communities, 1);
    let ca = community_of(&conn, "a");
    assert_ne!(ca, Some(0));
    assert_eq!(community_of(&conn, "b"), ca);
}

/// Guide 13: Full run assigns communities; after adding a file with
/// edges, an Incremental run re-detects so no community_id stays NULL.
#[test]
fn guide13_full_then_incremental_no_nulls() {
    let dir = temp_project("guide13");
    let src = "pub fn alpha() -> i32 { beta() }\npub fn beta() -> i32 { 2 }\n";
    write(&dir, "src/lib.rs", src);
    let db_path = dir.join("index.db");

    let result = run_index(
        &dir,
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
    let stats = result.communities.expect("detection must run on Full");
    assert!(stats.communities >= 1, "alpha/beta call edge must group");

    // Add a caller, then Incremental: detection re-runs fully.
    write(
        &dir,
        "src/lib.rs",
        &format!("{src}pub fn gamma() -> i32 {{ alpha() }}\n"),
    );
    let result = run_index(
        &dir,
        db::open(&db_path).unwrap(),
        IndexMode::Incremental,
        0,
        &[],
        None,
        Some(1.0),
        true,
        &agent_core::config::KnowledgeConfig::default(),
        Arc::new(|_| {}),
    )
    .unwrap();
    assert!(
        result.communities.is_some(),
        "detection must run on Incremental"
    );

    let conn = db::open(&db_path).unwrap();
    let nulls: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM code_entities WHERE community_id IS NULL",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(nulls, 0, "no NULL community_id may remain");
    let gamma_comm: Option<i64> = conn
        .query_row(
            "SELECT community_id FROM code_entities WHERE qualified_name LIKE '%gamma'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert!(
        gamma_comm.is_some_and(|c| c > 0),
        "gamma grouped via alpha edge"
    );
}

fn insert_entity_shared(conn: &rusqlite::Connection, entity_id: &str, qname: &str) {
    let name = qname.rsplit("::").next().unwrap_or(qname);
    conn.execute(
        "INSERT INTO code_entities (entity_id, name, qualified_name, entity_type,
             file_path, line_start, line_end, language, signature, body_hash,
             doc_comment, indexed_at, git_commit)
         VALUES (?1, ?2, ?3, 'Function', 'src/lib.rs', 1, 9, 'rust', 'fn shared()', ?4, 'shared token handler', 0, 'test')",
        rusqlite::params![entity_id, name, qname, entity_id],
    )
    .unwrap();
}

/// Guide 14: after detection, `community_id_filter` restricts hybrid
/// results to one community, and `context_community` reorders results
/// so the context community's entities rank first.
#[test]
fn guide14_community_filter_and_coherence_after_detection() {
    let dir = temp_project("guide14");
    let conn = db::open(&dir.join("index.db")).unwrap();
    for i in 1..=3 {
        insert_entity_shared(&conn, &format!("a{i}"), &format!("alpha::f{i}"));
        insert_entity_shared(&conn, &format!("b{i}"), &format!("beta::g{i}"));
    }
    for (x, y) in [(1, 2), (1, 3), (2, 3)] {
        insert_edge(
            &conn,
            &format!("a{x}"),
            &format!("a{y}"),
            &format!("alpha::f{x}"),
            &format!("alpha::f{y}"),
            "Calls",
            2.0,
        );
        insert_edge(
            &conn,
            &format!("b{x}"),
            &format!("b{y}"),
            &format!("beta::g{x}"),
            &format!("beta::g{y}"),
            "Calls",
            2.0,
        );
    }
    run_detection(&conn, 1.0, "test").unwrap();
    let ca = community_of(&conn, "a1").expect("a1 assigned");
    let cb = community_of(&conn, "b1").expect("b1 assigned");
    assert!(ca > 0 && cb > 0 && ca != cb, "ca={ca} cb={cb}");

    let bm25_dir = dir.join(knowledge::SEARCH_INDEX_REL_PATH);
    let (svc, rebuilt) =
        knowledge::search::SearchService::open_or_create(&bm25_dir, &conn).unwrap();
    let entities: i64 = conn
        .query_row("SELECT COUNT(*) FROM code_entities", [], |r| r.get(0))
        .unwrap();
    if rebuilt || svc.num_docs() != entities as u64 {
        svc.populate_full(&conn).unwrap();
    }
    let searcher =
        knowledge::hybrid::HybridSearcher::new(Some(svc), None, 60, true).with_root(dir.clone());
    use knowledge::hybrid::HybridOptions;

    // Filter: only clique-A entities may come back.
    let resp = searcher
        .search(
            &conn,
            "shared",
            &HybridOptions {
                community_id_filter: Some(ca as u32),
                ..Default::default()
            },
        )
        .unwrap();
    assert!(
        !resp.results.is_empty(),
        "filter search must return results"
    );
    for r in &resp.results {
        assert_eq!(
            community_of(&conn, &r.entity_id),
            Some(ca),
            "filtered result {} must be in community {ca}",
            r.entity_id
        );
    }

    // Coherence: with clique B as context, B entities rank first.
    let resp = searcher
        .search(
            &conn,
            "shared",
            &HybridOptions {
                context_community: Some(cb),
                ..Default::default()
            },
        )
        .unwrap();
    let comms: Vec<i64> = resp
        .results
        .iter()
        .map(|r| community_of(&conn, &r.entity_id).unwrap_or(-1))
        .collect();
    assert!(
        comms.contains(&ca) && comms.contains(&cb),
        "both cliques expected in pool, got {comms:?}"
    );
    assert_eq!(comms[0], cb, "context community must rank first: {comms:?}");
    let last_b = comms.iter().rposition(|&c| c == cb).unwrap();
    let first_a = comms.iter().position(|&c| c == ca).unwrap();
    assert!(last_b < first_a, "all B before all A expected: {comms:?}");
}

/// Guides 11+12 (merged, env-gated): run detection against this repo's
/// own index (writeback included), assert completeness + Q + budget,
/// and report top communities + loose spot-checks to AGENT_SMOKE_OUT.
#[test]
fn own_codebase_smoke_gated() {
    let Ok(root_raw) = std::env::var("AGENT_SMOKE_ROOT") else {
        return;
    };
    let root = PathBuf::from(root_raw);
    let (conn, _db_path) = db::open_project(&root).unwrap();

    let started = std::time::Instant::now();
    let stats = run_detection(&conn, 1.0, "smoke").unwrap();
    let elapsed = started.elapsed();

    let nulls: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM code_entities WHERE community_id IS NULL",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let total: i64 = conn
        .query_row("SELECT COUNT(*) FROM code_entities", [], |r| r.get(0))
        .unwrap();
    let snapshot = knowledge::louvain::status_snapshot(&conn).unwrap();

    // Spot-check 1: Tracer::record's community holds another trace:: entity.
    let tracer_comm: Option<i64> = conn
        .query_row(
            "SELECT community_id FROM code_entities
             WHERE qualified_name LIKE '%Tracer::record' LIMIT 1",
            [],
            |r| r.get(0),
        )
        .ok()
        .flatten();
    let tracer_check = match tracer_comm {
        Some(c) if c > 0 => {
            let n: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM code_entities
                     WHERE community_id = ?1 AND qualified_name LIKE '%trace::%'
                       AND qualified_name NOT LIKE '%Tracer::record'",
                    [c],
                    |r| r.get(0),
                )
                .unwrap_or(0);
            format!(
                "community {c} has {n} other trace:: entities -> {}",
                if n >= 1 { "PASS" } else { "FAIL" }
            )
        }
        other => format!("Tracer::record community = {other:?} -> FAIL"),
    };
    // Spot-check 2: some community groups ≥2 db:: entities together.
    let db_check_groups: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM (
                 SELECT community_id FROM code_entities
                 WHERE qualified_name LIKE '%db::%' AND community_id > 0
                 GROUP BY community_id HAVING COUNT(*) >= 2
             )",
            [],
            |r| r.get(0),
        )
        .unwrap_or(0);
    let db_check = format!(
        "communities with >=2 db:: entities: {db_check_groups} -> {}",
        if db_check_groups >= 1 { "PASS" } else { "FAIL" }
    );

    let mut report = String::new();
    report.push_str("own-codebase smoke (guides 11+12)\n");
    report.push_str(&format!("entities: {total}\n"));
    report.push_str(&format!(
        "elapsed_ms: {} (detection pass)\n",
        elapsed.as_millis()
    ));
    report.push_str(&format!(
        "communities: {} functional, {} isolated, Q={:.4} ({})\n",
        stats.communities,
        stats.isolated_entities,
        stats.modularity,
        knowledge::louvain::modularity_band(stats.modularity)
    ));
    report.push_str(&format!(
        "sweeps: {}, skipped_edges: {}, null_community_ids: {}\n",
        stats.sweeps, stats.skipped_edges, nulls
    ));
    report.push_str(&format!(
        "snapshot: functional={} isolated={} Q={:.4}\n",
        snapshot.functional, snapshot.isolated, snapshot.modularity
    ));
    report.push_str("top communities:\n");
    for c in &snapshot.top {
        report.push_str(&format!(
            "  {}  {} entities  lang={}  hub={}\n",
            c.name,
            c.entity_count,
            c.dominant_language.as_deref().unwrap_or("-"),
            c.hub_qualified_name.as_deref().unwrap_or("-")
        ));
    }
    report.push_str(&format!("tracer_check: {tracer_check}\n"));
    report.push_str(&format!("db_check: {db_check}\n"));
    eprintln!("{report}");
    if let Ok(out) = std::env::var("AGENT_SMOKE_OUT") {
        fs::write(&out, &report).unwrap();
    }

    assert_eq!(nulls, 0, "every entity must have a community_id");
    assert!(
        stats.modularity > 0.2,
        "own-codebase Q must exceed 0.2, got {}",
        stats.modularity
    );
    assert!(
        elapsed.as_secs() < 10,
        "detection must finish < 10s, took {elapsed:?}"
    );
    assert!(
        stats.sweeps < 100,
        "sweeps must stay < 100, got {}",
        stats.sweeps
    );
}
