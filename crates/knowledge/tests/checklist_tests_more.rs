//! Phase 1 Complete Checklist harness (part 2): hybrid RRF /
//! exact-name / suppression / fallback (§6.1, §6.2, §6.6, §6.7,
//! §13.2), DFPEP checklist timings (§11), and real-fastembed
//! semantic relevance (§5.4). Split from checklist_tests.rs to
//! respect the 400-line file rule.
#![allow(clippy::unwrap_used, clippy::panic)]

use agent_core::config::KnowledgeConfig;
use agent_core::db;
use agent_core::types::TaskComplexity;
use knowledge::coordinator::{run_index, IndexMode, PipelineProgress};
use knowledge::dfpep::{dfpep_walk, ChangeIntent, DFPEPConfig, DependencyTier};
use knowledge::embed::{
    EmbeddingProvider, EmbeddingService, FakeEmbedder, FastembedProvider, SemanticSearcher,
};
use knowledge::hybrid::{HybridOptions, HybridSearcher, MatchReason, SearchMode};
use knowledge::search::SearchService;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Instant;

static SEQ: AtomicUsize = AtomicUsize::new(0);

fn project(tag: &str, files: &[(&str, &str)]) -> PathBuf {
    let n = SEQ.fetch_add(1, Ordering::SeqCst);
    let root = std::env::temp_dir().join(format!("agent-check-{tag}-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    for (rel, content) in files {
        let p = root.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, content).unwrap();
    }
    root
}

fn noop() -> Arc<dyn Fn(PipelineProgress) + Send + Sync> {
    Arc::new(|_| {})
}

fn run_with(
    root: &Path,
    db_name: &str,
    embedding: Option<&EmbeddingService>,
) -> knowledge::coordinator::IndexResult {
    run_index(
        root,
        db::open(&root.join(".agent").join(db_name)).unwrap(),
        IndexMode::Full,
        1,
        &[],
        embedding,
        Some(1.0),
        true,
        &KnowledgeConfig::default(),
        noop(),
    )
    .unwrap()
}

fn open_db(root: &Path, db_name: &str) -> rusqlite::Connection {
    db::open(&root.join(".agent").join(db_name)).unwrap()
}

/// §6.1 hybrid RRF, §6.2 exact name, §6.6 suppression, §6.7
/// fallback, §13.2 ordering — with a FakeEmbedder session.
#[test]
fn s6_hybrid_rrf_exact_cache_fallback() {
    let root = project(
        "hybrid",
        &[(
            "src/lib.rs",
            "/// Alpha token handler.\npub fn alpha() -> i32 { 1 }\n\
             /// Beta token handler.\npub fn beta() -> i32 { 2 }\n\
             /// Gamma token handler.\npub fn gamma() -> i32 { 3 }\n\
             /// Delta token handler.\npub fn delta() -> i32 { 4 }\n",
        )],
    );
    let service = EmbeddingService::new(Box::new(FakeEmbedder::new("fake-check", 16, false)), 32);
    run_with(&root, "agent.db", Some(&service));
    let conn = open_db(&root, "agent.db");
    let semantic = Arc::new(
        SemanticSearcher::load_for_session(
            &conn,
            Arc::new(FakeEmbedder::new("fake-check", 16, false)),
        )
        .unwrap(),
    );
    let dir = root.join(knowledge::SEARCH_INDEX_REL_PATH);
    let (svc, _) = SearchService::open_or_create(&dir, &conn).unwrap();
    let searcher = HybridSearcher::new(Some(svc), Some(Arc::clone(&semantic)), 60, true);

    let resp = searcher
        .search(&conn, "token handler", &HybridOptions::default())
        .unwrap();
    assert_eq!(resp.search_mode, SearchMode::HybridRrf);
    assert!(resp.results.len() >= 3, "§13.2 at least 3 results");
    assert!(
        resp.results
            .windows(2)
            .all(|w| w[0].rrf_score >= w[1].rrf_score),
        "rrf descending"
    );
    assert!(resp.results.iter().all(|r| r.rrf_score > 0.0));
    assert!(
        resp.results[0].body.is_none(),
        "Tier 1 signatures only (§8.2)"
    );

    let exact = searcher
        .search(&conn, "alpha", &HybridOptions::default())
        .unwrap();
    assert_eq!(exact.search_mode, SearchMode::ExactName);
    assert_eq!(exact.results[0].match_reason, MatchReason::ExactNameMatch);

    let again = searcher
        .search(&conn, "token handler", &HybridOptions::default())
        .unwrap();
    assert!(again.cache_hit, "§6.6 suppression");
    assert_eq!(again.results.len(), resp.results.len());

    let fallback = HybridSearcher::new(None, Some(semantic), 60, true);
    let fb = fallback
        .search(&conn, "alpha tokens", &HybridOptions::default())
        .unwrap();
    assert_eq!(
        fb.search_mode,
        SearchMode::SemanticOnly,
        "§6.7 BM25-missing fallback"
    );
}

/// §11 DFPEP: Tier A callers, topo order, parallel groups,
/// BehaviorChange skip, cache row, complexity budget mapping.
#[test]
fn s11_dfpep_checklist() {
    let root = project(
        "dfpep",
        &[
            (
                "src/token.rs",
                "pub fn validate(t: &str) -> bool { !t.is_empty() }\n",
            ),
            (
                "src/auth.rs",
                "pub fn check_a(t: &str) -> bool { validate(t) }\n",
            ),
            (
                "src/api.rs",
                "pub fn check_b(t: &str) -> bool { validate(t) }\n",
            ),
        ],
    );
    run_with(&root, "agent.db", None);
    let conn = open_db(&root, "agent.db");
    let validate_id: String = conn
        .query_row(
            "SELECT entity_id FROM code_entities WHERE name = 'validate'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let config = DFPEPConfig::from_knowledge(&KnowledgeConfig::default());
    let t0 = Instant::now();
    let result = dfpep_walk(
        &conn,
        std::slice::from_ref(&validate_id),
        &[ChangeIntent::SignatureChange],
        "chk1",
        &config,
    )
    .unwrap();
    eprintln!("dfpep walk took {:?}", t0.elapsed());
    assert!(t0.elapsed().as_secs() < 5, "debug-generous timing bound");
    let by_name = |n: &str| {
        result
            .dependency_set
            .iter()
            .find(|e| e.qualified_name.contains(n))
            .unwrap_or_else(|| panic!("{n} in dependency set"))
    };
    let (a, b) = (by_name("check_a"), by_name("check_b"));
    assert_eq!(a.dependency_tier, DependencyTier::A, "direct caller Tier A");
    assert_eq!(b.dependency_tier, DependencyTier::A);
    let primary = by_name("validate");
    assert!(primary.topological_position < a.topological_position);
    assert!(primary.topological_position < b.topological_position);
    assert_eq!(
        a.parallel_group_id, b.parallel_group_id,
        "independent callers parallel"
    );
    assert_ne!(a.parallel_group_id, primary.parallel_group_id);

    let behavior = dfpep_walk(
        &conn,
        std::slice::from_ref(&validate_id),
        &[ChangeIntent::BehaviorChange],
        "chk2",
        &config,
    )
    .unwrap();
    assert!(
        behavior
            .dependency_set
            .iter()
            .all(|e| !e.qualified_name.contains("check_a")),
        "BehaviorChange skips callers (§11.4)"
    );

    let cached_rows: i64 = conn
        .query_row("SELECT COUNT(*) FROM dfpep_cache", [], |r| r.get(0))
        .unwrap();
    assert!(cached_rows >= 1, "cache row written (§11.8)");
    let again = dfpep_walk(
        &conn,
        &[validate_id],
        &[ChangeIntent::SignatureChange],
        "chk1",
        &config,
    )
    .unwrap();
    assert_eq!(
        again.dependency_set.len(),
        result.dependency_set.len(),
        "cache hit equal"
    );

    let want_budget = match result.estimated_complexity {
        TaskComplexity::Simple => 15_000,
        TaskComplexity::Moderate => 35_000,
        TaskComplexity::Complex => 75_000,
    };
    assert_eq!(
        result.estimated_token_budget, want_budget,
        "§11.9 budget mapping"
    );
}

/// §5.4/§5.5/§13.2 — real fastembed semantic relevance: a
/// natural-language query with no keyword overlap still ranks
/// the authentication/session entities first (cached model
/// reused from the workspace .agent/models).
#[test]
fn s5_real_fastembed_semantic_relevance() {
    let root = project(
        "realsem",
        &[
            (
                "src/auth.rs",
                "pub fn validate_token(t: &str) -> bool { !t.is_empty() }\n\
                 pub fn authenticate(t: &str) -> bool { validate_token(t) }\n",
            ),
            (
                "src/session.rs",
                "pub fn start_session() {}\npub fn monitor_session() {}\npub fn record_event() {}\n",
            ),
            (
                "src/kitchen.rs",
                "pub fn bake_bread() {}\npub fn fry_egg() {}\n",
            ),
        ],
    );
    let workspace = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap();
    let models_dir = workspace.join(".agent").join("models");
    let service = EmbeddingService::from_config(
        &agent_core::config::OllamaConfig::default(),
        32,
        &models_dir,
    )
    .unwrap();
    run_with(&root, "agent.db", Some(&service));
    let conn = open_db(&root, "agent.db");
    let provider: Arc<dyn EmbeddingProvider> =
        Arc::new(FastembedProvider::new(&models_dir).unwrap());
    let semantic = SemanticSearcher::load_for_session(&conn, provider).unwrap();
    let dir = root.join(knowledge::SEARCH_INDEX_REL_PATH);
    let (svc, _) = SearchService::open_or_create(&dir, &conn).unwrap();
    let searcher = HybridSearcher::new(Some(svc), Some(Arc::new(semantic)), 60, true);

    let resp = searcher
        .search(
            &conn,
            "check if a user is authenticated",
            &HybridOptions::default(),
        )
        .unwrap();
    assert!(resp.results.len() >= 3, "§13.2 at least 3 results");
    assert!(
        resp.results
            .windows(2)
            .all(|w| w[0].rrf_score >= w[1].rrf_score),
        "§13.2 rrf descending"
    );
    assert!(
        resp.results.iter().all(|r| r.rrf_score > 0.0),
        "§13.2 rrf populated"
    );
    assert!(
        resp.results
            .iter()
            .all(|r| r.semantic_score.is_none_or(|s| (0.0..=1.0).contains(&s))),
        "§5.5 semantic scores in [0,1]"
    );
    assert!(
        resp.results
            .iter()
            .any(|r| r.semantic_score.is_some_and(|s| s > 0.0)),
        "§5.4 semantic match present"
    );
    let top3: Vec<&str> = resp
        .results
        .iter()
        .take(3)
        .map(|r| r.name.as_str())
        .collect();
    eprintln!("semantic top3 (auth query): {top3:?}");
    assert!(
        top3.iter()
            .any(|n| n.contains("auth") || n.contains("validate")),
        "auth entity in top3: {top3:?}"
    );

    let resp2 = searcher
        .search(
            &conn,
            "session intelligence monitor",
            &HybridOptions::default(),
        )
        .unwrap();
    assert!(resp2.results.len() >= 3, "§13.2 session query >= 3 results");
    let top3b: Vec<&str> = resp2
        .results
        .iter()
        .take(3)
        .map(|r| r.name.as_str())
        .collect();
    eprintln!("semantic top3 (session query): {top3b:?}");
    assert!(
        top3b.iter().any(|n| n.contains("session")),
        "session entity in top3: {top3b:?}"
    );
}
