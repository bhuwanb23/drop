//! Sub-phase 1.4 integration tests (guide test 13 e2e; tokenizer/search
//! unit-level guide tests live in src/tokenizer.rs and src/search.rs).

#![allow(clippy::unwrap_used, clippy::panic)]

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use agent_core::db;
use knowledge::coordinator::{run_index, IndexMode};
use knowledge::search::{SearchOptions, SearchService};

fn temp_project(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "knowledge-bm25-{tag}-{}-{}",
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

fn run(dir: &Path, mode: IndexMode) -> knowledge::coordinator::IndexResult {
    let conn = db::open(&dir.join("index.db")).unwrap();
    run_index(
        dir,
        conn,
        mode,
        0,
        &[],
        None,
        None,
        true,
        &agent_core::config::KnowledgeConfig::default(),
        Arc::new(|_| {}),
    )
    .unwrap()
}

fn open_service(dir: &Path) -> (rusqlite::Connection, SearchService) {
    let conn = db::open(&dir.join("index.db")).unwrap();
    let index_dir = dir.join(knowledge::SEARCH_INDEX_REL_PATH);
    let (svc, _rebuilt) = SearchService::open_or_create(&index_dir, &conn).unwrap();
    (conn, svc)
}

fn entity_ids_named(conn: &rusqlite::Connection, name: &str) -> Vec<String> {
    let mut stmt = conn
        .prepare("SELECT entity_id FROM code_entities WHERE name = ?1")
        .unwrap();
    let rows = stmt.query_map([name], |r| r.get::<_, String>(0)).unwrap();
    rows.map(|r| r.unwrap()).collect()
}

/// Guide test 13: Full rebuild populates BM25; editing a file and running
/// Incremental makes the new function findable and the old one gone.
#[test]
fn guide13_end_to_end_incremental_bm25() {
    let dir = temp_project("e2e");
    write(&dir, "src/lib.rs", "pub fn alpha_fn() -> u32 { 1 }\n");

    let full = run(&dir, IndexMode::Full);
    let bm25 = full.bm25.expect("full run maintains BM25 index");
    assert!(bm25.documents >= 1, "documents: {}", bm25.documents);

    let (conn, svc) = open_service(&dir);
    let alpha_ids = entity_ids_named(&conn, "alpha_fn");
    assert_eq!(alpha_ids.len(), 1);
    let hits = svc
        .search(&conn, "alpha", &SearchOptions::default())
        .unwrap();
    assert!(
        hits.iter().any(|h| h.entity_id == alpha_ids[0]),
        "alpha_fn findable after full rebuild: {hits:?}"
    );
    drop(svc);
    drop(conn);

    write(&dir, "src/lib.rs", "pub fn beta_fn() -> u32 { 2 }\n");
    let incr = run(&dir, IndexMode::Incremental);
    assert!(incr.bm25.is_some(), "incremental run maintains BM25");

    let (conn, svc) = open_service(&dir);
    let beta_ids = entity_ids_named(&conn, "beta_fn");
    assert_eq!(beta_ids.len(), 1);
    let hits = svc
        .search(&conn, "beta", &SearchOptions::default())
        .unwrap();
    assert!(
        hits.iter().any(|h| h.entity_id == beta_ids[0]),
        "beta_fn findable after incremental update: {hits:?}"
    );
    let stale = svc
        .search(&conn, "alpha_fn", &SearchOptions::default())
        .unwrap();
    assert!(
        stale.iter().all(|h| h.entity_id != alpha_ids[0]),
        "removed alpha_fn no longer returned: {stale:?}"
    );
    drop(svc);
    fs::remove_dir_all(&dir).ok();
}

/// Guide test 9: 10 concurrent searches are error-free and deterministic.
/// (std threads stand in for tokio tasks — knowledge has no tokio dep;
/// what is being proven is SearchService Sync-ness + snapshot isolation.)
#[test]
fn guide9_concurrent_search_deterministic() {
    let dir = temp_project("concurrent");
    let mut src = String::new();
    for i in 0..12 {
        src.push_str(&format!("pub fn handler_{i}() -> u32 {{ {i} }}\n"));
    }
    src.push_str("pub fn token_validator() -> bool { true }\n");
    src.push_str("pub struct TokenStore;\n");
    write(&dir, "src/lib.rs", &src);
    run(&dir, IndexMode::Full);

    let (conn, svc) = open_service(&dir);
    drop(conn);
    let svc = Arc::new(svc);
    let db_path = dir.join("index.db");
    let queries = ["handler", "token validator", "handler_3"];
    let results: Vec<(String, Vec<knowledge::search::BM25Result>)> = std::thread::scope(|scope| {
        let mut handles = Vec::new();
        for i in 0..10 {
            let svc = Arc::clone(&svc);
            let db_path = db_path.clone();
            let query = queries[i % queries.len()];
            handles.push(scope.spawn(move || {
                let conn = db::open(&db_path).unwrap();
                let found = svc.search(&conn, query, &SearchOptions::default()).unwrap();
                (query.to_string(), found)
            }));
        }
        handles
            .into_iter()
            .map(|h| h.join().unwrap())
            .collect::<Vec<_>>()
    });
    assert_eq!(results.len(), 10);
    for q in queries {
        let group: Vec<&Vec<knowledge::search::BM25Result>> = results
            .iter()
            .filter(|(name, _)| name == q)
            .map(|(_, found)| found)
            .collect();
        assert!(group.len() >= 3, "query {q} ran on multiple threads");
        for other in &group[1..] {
            assert_eq!(*other, group[0], "deterministic results for {q}");
        }
    }
    drop(svc);
    fs::remove_dir_all(&dir).ok();
}

/// Guide test 11: search latency over a ~1,200-entity generated corpus —
/// average under the guide's 10 ms/query target (measured value printed).
#[test]
fn guide11_search_performance() {
    let dir = temp_project("perf");
    for i in 0..30 {
        let mut src = String::new();
        for j in 0..40 {
            src.push_str(&format!("pub fn handle_{i}_{j}() -> u32 {{ {j} }}\n"));
        }
        write(&dir, &format!("src/m{i}.rs"), &src);
    }
    let full = run(&dir, IndexMode::Full);
    assert!(
        full.entities_extracted >= 1000,
        "generated corpus entities: {}",
        full.entities_extracted
    );

    let (conn, svc) = open_service(&dir);
    assert!(svc.num_docs() >= 1000, "docs: {}", svc.num_docs());
    let queries = [
        "handle 7",
        "handle_12_3",
        "handle",
        "token validator",
        "nonexistent_term_xyz",
    ];
    let mut durations = Vec::new();
    for i in 0..100 {
        let q = queries[i % queries.len()];
        let started = std::time::Instant::now();
        let found = svc.search(&conn, q, &SearchOptions::default()).unwrap();
        let _ = found;
        durations.push(started.elapsed());
    }
    let total: std::time::Duration = durations.iter().sum();
    let avg = total.as_secs_f64() / durations.len() as f64;
    let max = durations.iter().max().unwrap();
    eprintln!(
        "guide11: 100 searches avg {:.3}ms max {:?} total {:?}",
        avg * 1000.0,
        max,
        total
    );
    assert!(
        total.as_secs() < 5,
        "100 searches took {total:?} (>= 5s bound)"
    );
    assert!(avg < 0.010, "average search {avg:.4}s exceeds 10ms target");
    drop(svc);
    fs::remove_dir_all(&dir).ok();
}
