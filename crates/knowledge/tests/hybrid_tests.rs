//! Sub-phase 1.6 integration tests: temp-project e2e, guide 4
//! adaptation (deterministic synthetic vectors) + gated real-fastembed
//! recall, and the env-gated guide-12 own-codebase smoke.

#![allow(clippy::unwrap_used, clippy::panic)]

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use agent_core::config::OllamaConfig;
use agent_core::db;
use knowledge::coordinator::{run_index, IndexMode};
use knowledge::embed::{
    EmbeddingCache, EmbeddingProvider, EmbeddingService, FakeEmbedder, FastembedProvider,
    SemanticSearcher,
};
use knowledge::hybrid::{HybridOptions, HybridSearcher, SearchMode};
use knowledge::search::{SearchOptions, SearchService};

fn temp_project(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "knowledge-hybrid-{tag}-{}-{}",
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

fn semantic_tests_enabled() -> bool {
    std::env::var("AGENT_SEMANTIC_TESTS")
        .map(|v| v == "1")
        .unwrap_or(false)
}

fn open_hybrid(
    dir: &Path,
    conn: &rusqlite::Connection,
    semantic: Option<Arc<SemanticSearcher>>,
) -> HybridSearcher {
    let bm25_dir = dir.join(knowledge::SEARCH_INDEX_REL_PATH);
    let (svc, rebuilt) = SearchService::open_or_create(&bm25_dir, conn).unwrap();
    // Populate when the index was (re)created empty OR when its document
    // count lags code_entities (a recreated dir looks "healthy" to
    // open_or_create on later opens) — mirrors bm25_step/status checks.
    let entities: i64 = conn
        .query_row("SELECT COUNT(*) FROM code_entities", [], |r| r.get(0))
        .unwrap();
    if rebuilt || svc.num_docs() != entities as u64 {
        svc.populate_full(conn).unwrap();
    }
    HybridSearcher::new(Some(svc), semantic, 60, true).with_root(dir.to_path_buf())
}

/// E2E: Full index with a FakeEmbedder service, then hybrid search and
/// suppression (guide test 11 at service level).
#[test]
fn e2e_hybrid_search_and_suppression() {
    let dir = temp_project("e2e");
    write(
        &dir,
        "src/lib.rs",
        "/// Alpha tokens handler.\npub fn alpha() -> i32 { 1 }\n/// Beta tokens handler.\npub fn beta() -> i32 { 2 }\n",
    );
    let db_path = dir.join("index.db");
    let service = EmbeddingService::new(Box::new(FakeEmbedder::new("fake-e2e", 16, false)), 32);
    let result = run_index(
        &dir,
        db::open(&db_path).unwrap(),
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
    assert!(result.embeddings.is_some(), "Full run embeds");

    let conn = db::open(&db_path).unwrap();
    let semantic = SemanticSearcher::load_for_session(
        &conn,
        Arc::new(FakeEmbedder::new("fake-e2e", 16, false)),
    )
    .unwrap();
    assert!(semantic.valid_count() >= 2);
    let searcher = open_hybrid(&dir, &conn, Some(Arc::new(semantic)));

    let resp = searcher
        .search(&conn, "alpha tokens", &HybridOptions::default())
        .unwrap();
    assert_eq!(resp.search_mode, SearchMode::HybridRrf);
    assert!(resp.bm25_available && resp.semantic_available);
    assert!(!resp.results.is_empty());
    assert!(
        resp.results[0].signature.contains("alpha"),
        "top hit: {:?}",
        resp.results[0]
    );
    assert!(resp.results[0].bm25_score.is_some());
    assert!(!resp.cache_hit);

    let again = searcher
        .search(&conn, "alpha tokens", &HybridOptions::default())
        .unwrap();
    assert!(again.cache_hit, "identical query must be suppressed");
    assert_eq!(again.results.len(), resp.results.len());
    assert_eq!(again.results[0].entity_id, resp.results[0].entity_id);
    drop(conn);
    fs::remove_dir_all(&dir).ok();
}

fn insert_entity(
    conn: &rusqlite::Connection,
    id: &str,
    name: &str,
    qname: &str,
    signature: &str,
    doc: &str,
) {
    conn.execute(
        "INSERT INTO code_entities (entity_id, name, qualified_name, entity_type,
             file_path, line_start, line_end, language, signature, body_hash,
             doc_comment, indexed_at, git_commit)
         VALUES (?1, ?2, ?3, 'Function', 'src/lib.rs', 1, 3, 'rust', ?4, 'h', ?5, 0, 'test')",
        rusqlite::params![id, name, qname, signature, doc],
    )
    .unwrap();
}

/// Guide 4 (adapted, deterministic): entities whose wording misses the
/// query entirely are still promoted by RRF via semantic vectors.
#[test]
fn semantic_recall_promotes_bm25_misses() {
    let dir = temp_project("guide4ad");
    let db_path = dir.join("index.db");
    let conn = db::open(&db_path).unwrap();
    insert_entity(
        &conn,
        "e1",
        "validate_jwt",
        "crate::validate_jwt",
        "pub fn validate_jwt(s: &str)",
        "Checks a JWT bearer string.",
    );
    insert_entity(
        &conn,
        "e2",
        "check_credential",
        "crate::check_credential",
        "pub fn check_credential(s: &str)",
        "Inspects a presented credential header.",
    );
    insert_entity(
        &conn,
        "e3",
        "inspect_header",
        "crate::inspect_header",
        "pub fn inspect_header(s: &str)",
        "Looks over a presented header value.",
    );
    insert_entity(
        &conn,
        "e4",
        "unrelated_sort",
        "crate::unrelated_sort",
        "pub fn unrelated_sort(v: &mut Vec<i32>)",
        "Sorts numbers in place.",
    );

    let query = "verify authentication token";
    // BM25 alone: vocabulary mismatch → none of e1..e3.
    let (svc, _rebuilt) = SearchService::open_or_create(&dir.join("bm25"), &conn).unwrap();
    svc.populate_full(&conn).unwrap();
    let bm25_only = svc
        .search(
            &conn,
            query,
            &SearchOptions {
                limit: 10,
                ..SearchOptions::default()
            },
        )
        .unwrap();
    let bm25_ids: Vec<&str> = bm25_only.iter().map(|h| h.entity_id.as_str()).collect();
    assert!(
        bm25_ids.iter().all(|id| !["e1", "e2", "e3"].contains(id)),
        "BM25 must miss the concept entities, got {bm25_ids:?}"
    );

    // Semantic cache: e1..e3 get the exact query vector (cosine 1.0);
    // e4 gets an orthogonal-ish vector.
    let fake = FakeEmbedder::new("fake-hybrid", 8, false);
    let qvec = fake
        .embed_batch(&[knowledge::embed::query_input(query, false)])
        .unwrap()[0]
        .clone();
    let mut ortho = vec![0.0f32; 8];
    ortho[0] = if qvec[0].abs() < 0.5 { 1.0 } else { -1.0 };
    let cache = EmbeddingCache::from_rows(
        "fake-hybrid",
        8,
        vec![
            ("e1".to_string(), qvec.clone()),
            ("e2".to_string(), qvec.clone()),
            ("e3".to_string(), qvec),
            ("e4".to_string(), ortho),
        ],
    );
    let semantic = Arc::new(SemanticSearcher::new(
        Arc::new(FakeEmbedder::new("fake-hybrid", 8, false)),
        cache,
    ));
    let (svc2, _rebuilt2) = SearchService::open_or_create(&dir.join("bm25"), &conn).unwrap();
    let searcher = HybridSearcher::new(Some(svc2), Some(semantic), 60, true);
    let resp = searcher
        .search(&conn, query, &HybridOptions::default())
        .unwrap();
    assert_eq!(resp.search_mode, SearchMode::HybridRrf);
    let top3: Vec<&str> = resp
        .results
        .iter()
        .take(3)
        .map(|r| r.entity_id.as_str())
        .collect();
    assert_eq!(
        top3.iter().collect::<std::collections::HashSet<_>>(),
        ["e1", "e2", "e3"]
            .iter()
            .collect::<std::collections::HashSet<_>>(),
        "all three semantic-recall entities in top 3, got {top3:?}"
    );
    for r in resp
        .results
        .iter()
        .filter(|r| ["e1", "e2", "e3"].contains(&r.entity_id.as_str()))
    {
        assert_eq!(r.match_reason, knowledge::hybrid::MatchReason::SemanticOnly);
        assert!(r.semantic_score.is_some());
    }
    drop(conn);
    fs::remove_dir_all(&dir).ok();
}

/// Guide 4 (real, gated): fastembed conceptual recall promotes
/// differently-named auth validators BM25 alone would miss.
#[test]
fn guide4_real_fastembed_recall() {
    if !semantic_tests_enabled() {
        eprintln!("skipping guide4-real (set AGENT_SEMANTIC_TESTS=1 to run)");
        return;
    }
    let dir = temp_project("guide4real");
    write(
        &dir,
        "src/lib.rs",
        "/// Checks a JWT bearer string.\npub fn validate_jwt(s: &str) -> bool { !s.is_empty() }\n\
         /// Inspects a presented credential header.\npub fn check_credential(s: &str) -> bool { !s.is_empty() }\n\
         /// Looks over a presented header value.\npub fn inspect_header(s: &str) -> bool { !s.is_empty() }\n\
         /// Sorts numbers in place.\npub fn unrelated_sort(v: &mut Vec<i32>) { v.sort(); }\n",
    );
    let db_path = dir.join("index.db");
    let models_cache = dir.join(".agent/models");
    let service = EmbeddingService::from_config(&OllamaConfig::default(), 32, &models_cache)
        .expect("fastembed fallback service");
    assert_eq!(service.provider.model_name(), "all-MiniLM-L6-v2");
    let result = run_index(
        &dir,
        db::open(&db_path).unwrap(),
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
    assert!(result.embeddings.is_some());

    let conn = db::open(&db_path).unwrap();
    let id_of = |name: &str| -> String {
        conn.query_row(
            "SELECT entity_id FROM code_entities WHERE qualified_name LIKE ?1",
            rusqlite::params![format!("%{name}")],
            |r| r.get(0),
        )
        .unwrap_or_else(|_| panic!("entity {name} not indexed"))
    };
    let targets = [
        id_of("validate_jwt"),
        id_of("check_credential"),
        id_of("inspect_header"),
    ];

    // BM25-only top-5 for comparison.
    let (svc, _rebuilt) =
        SearchService::open_or_create(&dir.join(knowledge::SEARCH_INDEX_REL_PATH), &conn).unwrap();
    let bm25_top: Vec<String> = svc
        .search(
            &conn,
            "verify authentication token",
            &SearchOptions {
                limit: 5,
                ..SearchOptions::default()
            },
        )
        .unwrap()
        .iter()
        .map(|h| h.entity_id.clone())
        .collect();

    let provider: Arc<dyn EmbeddingProvider> =
        Arc::new(FastembedProvider::new(&models_cache).unwrap());
    let semantic = SemanticSearcher::load_for_session(&conn, provider).unwrap();
    let (svc2, _rebuilt2) =
        SearchService::open_or_create(&dir.join(knowledge::SEARCH_INDEX_REL_PATH), &conn).unwrap();
    let searcher = HybridSearcher::new(Some(svc2), Some(Arc::new(semantic)), 60, true);
    let resp = searcher
        .search(
            &conn,
            "verify authentication token",
            &HybridOptions::default(),
        )
        .unwrap();
    let top5: Vec<&str> = resp
        .results
        .iter()
        .take(5)
        .map(|r| r.entity_id.as_str())
        .collect();
    let found: Vec<&String> = targets
        .iter()
        .filter(|t| top5.contains(&t.as_str()))
        .collect();
    assert!(
        found.len() >= 2,
        "at least 2 of 3 auth validators in top 5 (got {found:?}, top5={top5:?}, bm25={bm25_top:?})"
    );
    assert!(
        targets.iter().any(|t| !bm25_top.contains(t)),
        "BM25 alone must miss at least one target (bm25={bm25_top:?})"
    );
    drop(conn);
    fs::remove_dir_all(&dir).ok();
}

/// Guide 12 (env-gated live smoke): run against this repo's own index
/// when AGENT_SMOKE_ROOT points at a project with a built `.agent` DB.
/// Assertions are loose (manual verification per the guide); the top
/// hits are printed for the record.
#[test]
fn guide12_own_codebase_smoke() {
    let Some(root) = std::env::var_os("AGENT_SMOKE_ROOT") else {
        eprintln!("skipping guide12 smoke (set AGENT_SMOKE_ROOT)");
        return;
    };
    let root = PathBuf::from(root);
    let (conn, _db_path) = db::open_project(&root).unwrap();
    let models_cache = root.join(knowledge::MODELS_REL_PATH);
    let provider: Arc<dyn EmbeddingProvider> =
        Arc::new(FastembedProvider::new(&models_cache).unwrap());
    let semantic = SemanticSearcher::load_for_session(&conn, provider).unwrap();
    let searcher = open_hybrid(&root, &conn, Some(Arc::new(semantic)));

    let mut report = String::new();
    for query in ["SIM session intelligence monitor", "budget token counting"] {
        let resp = searcher
            .search(&conn, query, &HybridOptions::default())
            .unwrap();
        report.push_str(&format!(
            "smoke query {query:?} mode={:?} pool={}\n",
            resp.search_mode, resp.total_pool_size
        ));
        for r in resp.results.iter().take(5) {
            report.push_str(&format!(
                "  {}. {} <{}> rrf={:.5} bm25={:?} sem={:?} {:?}\n",
                r.rank,
                r.qualified_name,
                r.file_path,
                r.rrf_score,
                r.bm25_score,
                r.semantic_score,
                r.match_reason
            ));
        }
        assert!(
            !resp.results.is_empty(),
            "smoke query {query:?} returned nothing"
        );
    }

    let outcome = knowledge::read_tools::get_callers_tool(&conn, "record", None, 1).unwrap();
    report.push_str(&format!(
        "smoke get_callers(record) outcome_kind={}\n",
        match &outcome {
            knowledge::read_tools::GetCallersOutcome::Found(r) =>
                format!("Found(target={}, total={})", r.target, r.total_callers),
            knowledge::read_tools::GetCallersOutcome::NotFound => "NotFound".to_string(),
            knowledge::read_tools::GetCallersOutcome::Ambiguous(qs) =>
                format!("Ambiguous({})", qs.join(", ")),
        }
    ));
    eprintln!("{report}");
    if let Ok(out_path) = std::env::var("AGENT_SMOKE_OUT") {
        let _ = fs::write(&out_path, &report);
    }
    assert!(
        !matches!(outcome, knowledge::read_tools::GetCallersOutcome::NotFound),
        "record entity should resolve in this codebase"
    );
    drop(conn);
}
