//! Sub-phase 1.5 integration tests: guide 13 (adapted e2e with a fake
//! provider injected through `run_index`) and the gated real-model tests
//! 9 (recall) and 12 (fallback provider), enabled with
//! `AGENT_SEMANTIC_TESTS=1` (they download the fastembed model on first
//! use). Mechanics are covered deterministically in `embed.rs` units.

#![allow(clippy::unwrap_used, clippy::panic)]

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use agent_core::db;
use knowledge::coordinator::{run_index, IndexMode};
use knowledge::embed::{
    run_embedding_pass, EmbeddingProvider, EmbeddingService, FakeEmbedder, FastembedProvider,
    SemanticSearcher,
};

fn temp_project(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "knowledge-embed-{tag}-{}-{}",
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

fn db_file(dir: &Path) -> PathBuf {
    dir.join("index.db")
}

fn semantic_tests_enabled() -> bool {
    std::env::var("AGENT_SEMANTIC_TESTS")
        .map(|v| v == "1")
        .unwrap_or(false)
}

fn temp_cache_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("agent-fastembed-{tag}-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn insert_entity(conn: &rusqlite::Connection, entity_id: &str, qname: &str, doc: &str) {
    let name = qname.rsplit("::").next().unwrap_or(qname);
    conn.execute(
        "INSERT INTO code_entities (entity_id, name, qualified_name, entity_type,
             file_path, line_start, line_end, language, signature, body_hash,
             doc_comment, indexed_at, git_commit)
         VALUES (?1, ?2, ?3, 'Function', 'src/lib.rs', 1, 9, 'rust', 'fn x()', ?4, ?5, 0, 'test')",
        rusqlite::params![entity_id, name, qname, entity_id, doc],
    )
    .unwrap();
}

/// Guide 13 (adapted) — FakeEmbedder injected through `run_index`:
/// Full populates `entity_embeddings`; modifying a file then running
/// Incremental re-embeds the changed entity and drops the deleted one.
#[test]
fn full_then_incremental_embedding_lifecycle() {
    let dir = temp_project("e2e");
    write(
        &dir,
        "src/lib.rs",
        "pub fn alpha() -> i32 { 1 }\npub fn beta() -> i32 { 2 }\n",
    );
    let service = EmbeddingService::new(Box::new(FakeEmbedder::new("fake-e2e", 16, false)), 32);

    let result = run_index(
        &dir,
        db::open(&db_file(&dir)).unwrap(),
        IndexMode::Full,
        0,
        &[],
        Some(&service),
        None,
        true,
        &agent_core::config::KnowledgeConfig::default(),
        Arc::new(|_| {}),
    )
    .unwrap();
    let stats = result.embeddings.expect("embedding stats on Full");
    assert_eq!(stats.model_name, "fake-e2e");
    assert!(stats.embedded >= 2, "embedded {}", stats.embedded);
    assert_eq!(stats.failed_batches, 0);

    let conn = db::open(&db_file(&dir)).unwrap();
    let (entities, rows): (i64, i64) = conn
        .query_row(
            "SELECT (SELECT COUNT(*) FROM code_entities),
                    (SELECT COUNT(*) FROM entity_embeddings WHERE model_name = 'fake-e2e')",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(entities, rows, "every entity embedded after Full");

    // Modify: alpha's body changes (stale), beta deleted, gamma added.
    write(
        &dir,
        "src/lib.rs",
        "pub fn alpha() -> i32 { 42 }\npub fn gamma() -> i32 { 3 }\n",
    );
    let result = run_index(
        &dir,
        db::open(&db_file(&dir)).unwrap(),
        IndexMode::Incremental,
        0,
        &[],
        Some(&service),
        None,
        true,
        &agent_core::config::KnowledgeConfig::default(),
        Arc::new(|_| {}),
    )
    .unwrap();
    let stats = result.embeddings.expect("embedding stats on Incremental");
    assert!(
        stats.embedded >= 2,
        "changed + new entities re-embedded, got {}",
        stats.embedded
    );

    let conn = db::open(&db_file(&dir)).unwrap();
    let beta_rows: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM entity_embeddings ee
             JOIN code_entities ce ON ce.entity_id = ee.entity_id
             WHERE ce.qualified_name LIKE '%beta%'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(beta_rows, 0, "deleted entity's embedding row is gone");
    let stale: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM entity_embeddings ee
             JOIN code_entities ce ON ce.entity_id = ee.entity_id
             WHERE COALESCE(ee.source_hash, '') != COALESCE(ce.body_hash, '')",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(stale, 0, "no stale embeddings remain");
    drop(conn);
    fs::remove_dir_all(&dir).ok();
}

/// Guide 9 (gated, real fastembed) — semantic recall: a query about
/// connection pooling must rank the pooling function first.
#[test]
fn guide9_real_fastembed_recall() {
    if !semantic_tests_enabled() {
        eprintln!("skipping guide 9 (set AGENT_SEMANTIC_TESTS=1 to run)");
        return;
    }
    let project = temp_project("recall9");
    let conn = db::open(&db_file(&project)).unwrap();
    insert_entity(
        &conn,
        "pool-1",
        "crate::db::configure_connection_pool",
        "Sets up a database connection pool with retry backoff for queries.",
    );
    insert_entity(
        &conn,
        "parse-1",
        "crate::config::parse_settings_file",
        "Parses the YAML configuration file into settings struct.",
    );
    insert_entity(
        &conn,
        "image-1",
        "crate::img::resize_bitmap",
        "Resizes and crops a raster image bitmap to fit bounds.",
    );
    let cache_dir = temp_cache_dir("guide9");
    let provider: Arc<dyn EmbeddingProvider> =
        Arc::new(FastembedProvider::new(&cache_dir).unwrap());
    let stats = run_embedding_pass(&conn, &*provider, 32, usize::MAX).unwrap();
    assert_eq!(stats.embedded, 3);
    assert_eq!(stats.failed_batches, 0);

    let searcher = SemanticSearcher::load_for_session(&conn, provider).unwrap();
    let hits = searcher
        .search("database connection pooling", 3, None)
        .unwrap();
    assert!(!hits.is_empty(), "expected semantic hits");
    assert_eq!(
        hits[0].entity_id, "pool-1",
        "pooling query must rank the pool function first: {hits:?}"
    );
    assert!(hits[0].semantic_score > 0.0 && hits[0].semantic_score <= 1.0);
    drop(conn);
    fs::remove_dir_all(&project).ok();
}

/// Guide 12 (gated, real fastembed) — fallback provider activation:
/// the fastembed provider constructs and yields 384-dim finite vectors
/// (the selection half is covered by the guide-1 unit tests).
#[test]
fn guide12_real_fastembed_fallback_provider() {
    if !semantic_tests_enabled() {
        eprintln!("skipping guide 12 (set AGENT_SEMANTIC_TESTS=1 to run)");
        return;
    }
    let cache_dir = temp_cache_dir("guide12");
    let provider = FastembedProvider::new(&cache_dir).unwrap();
    assert_eq!(provider.model_name(), "all-MiniLM-L6-v2");
    assert_eq!(provider.dimensions(), 384);
    assert!(!provider.asymmetric());
    let vecs = provider.embed_batch(&["hello world".to_string()]).unwrap();
    assert_eq!(vecs.len(), 1);
    assert_eq!(vecs[0].len(), 384);
    assert!(vecs[0].iter().all(|v| v.is_finite()));
}
