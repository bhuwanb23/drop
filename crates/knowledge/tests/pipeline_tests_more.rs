//! Sub-phase 1.12 pipeline tests (guides 1, 2, 3, 4): full
//! fixture run, incremental reindex, embedding-unavailable
//! degradation, BM25 corruption recovery. Guides 5-9, 11 live
//! in pipeline_tests.rs; 10/12 in pipeline_gate_tests.rs.
#![allow(clippy::unwrap_used, clippy::panic)]

use agent_core::config::KnowledgeConfig;
use agent_core::db;
use knowledge::coordinator::{maybe_reindex, run_index, IndexMode, PipelineProgress, StageStatus};
use knowledge::search::{BM25Result, SearchOptions, SearchService};
use knowledge::verification::{CheckStatus, VerificationStatus};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Instant;

static SEQ: AtomicUsize = AtomicUsize::new(0);

fn project(tag: &str, files: &[(&str, &str)]) -> PathBuf {
    let n = SEQ.fetch_add(1, Ordering::SeqCst);
    let root =
        std::env::temp_dir().join(format!("agent-pipe-more-{tag}-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    for (rel, content) in files {
        let p = root.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, content).unwrap();
    }
    root
}

fn noop_progress() -> Arc<dyn Fn(PipelineProgress) + Send + Sync> {
    Arc::new(|_| {})
}

fn run_full(root: &Path, run_schema: bool) -> knowledge::coordinator::IndexResult {
    let db_path = root.join(".agent/agent.db");
    run_index(
        root,
        db::open(&db_path).unwrap(),
        IndexMode::Full,
        1,
        &[],
        None,
        Some(1.0),
        run_schema,
        &KnowledgeConfig::default(),
        noop_progress(),
    )
    .unwrap()
}

fn open_db(root: &Path) -> rusqlite::Connection {
    db::open(&root.join(".agent/agent.db")).unwrap()
}

fn count(conn: &rusqlite::Connection, sql: &str) -> i64 {
    conn.query_row(sql, [], |r| r.get(0)).unwrap()
}

fn bm25_search(root: &Path, conn: &rusqlite::Connection, query: &str) -> Vec<BM25Result> {
    let dir = root.join(knowledge::SEARCH_INDEX_REL_PATH);
    let (svc, _) = SearchService::open_or_create(&dir, conn).unwrap();
    svc.search(
        conn,
        query,
        &SearchOptions {
            limit: 10,
            internal_limit: None,
            entity_type_filter: None,
            language_filter: None,
            exclude_tests: false,
            community_bias: None,
        },
    )
    .unwrap()
}

const BIG_FIXTURE: &[(&str, &str)] = &[
    (
        "src/auth.rs",
        "pub fn validate_token(token: &str) -> bool { !token.is_empty() }\n\
         pub fn authenticate(token: &str) -> bool { validate_token(token) }\n",
    ),
    (
        "src/db.rs",
        "pub fn connect() -> bool { true }\n\
         pub fn query_users() -> bool { connect() }\n",
    ),
    (
        "src/api.rs",
        "pub fn handle_login(token: &str) -> bool { authenticate(token) }\n\
         pub fn handle_status() -> bool { query_users() }\n",
    ),
    (
        "src/util.rs",
        "pub fn hash_password(pw: &str) -> String { pw.to_string() }\n\
         pub fn log_event(msg: &str) { let _ = hash_password(msg); }\n",
    ),
    (
        "src/main.rs",
        "fn main() { let _ = handle_login(\"x\"); let _ = handle_status(); }\n",
    ),
    (
        "app.py",
        "from service import charge_card\n\n\ndef process_order():\n    return charge_card(10)\n",
    ),
    ("service.py", "def charge_card(amount):\n    return amount > 0\n"),
    (
        "utils.py",
        "def format_price(amount):\n    return str(amount)\n",
    ),
    (
        "migrations/0001_init.sql",
        "CREATE TABLE users (id INTEGER PRIMARY KEY, name TEXT NOT NULL);\n\
         CREATE TABLE orders (id INTEGER PRIMARY KEY, user_id INTEGER REFERENCES users(id));\n",
    ),
    (
        "models.py",
        "from django.db import models\n\n\n\
         class Customer(models.Model):\n    name = models.CharField(max_length=100)\n    email = models.EmailField()\n",
    ),
];

/// Guide test 1 — fixture project (5 Rust + 3 Python + 1 SQL +
/// Django models) Full run: counts > 0, every entity assigned a
/// community, BM25 finds a known fn, verification has no Fail.
#[test]
fn test1_fixture_project_full_run() {
    let root = project("full", BIG_FIXTURE);
    let result = run_full(&root, true);
    assert!(result.entities_extracted > 0);
    assert_eq!(result.stages.len(), 11);

    let conn = open_db(&root);
    assert!(
        count(
            &conn,
            "SELECT COUNT(*) FROM code_entities WHERE language = 'python'"
        ) > 0
    );
    assert!(
        count(&conn, "SELECT COUNT(*) FROM schema_tables") > 0,
        "SAMI composed"
    );
    assert_eq!(
        count(
            &conn,
            "SELECT COUNT(*) FROM code_entities WHERE community_id IS NULL"
        ),
        0,
        "every entity assigned to a community"
    );
    let hits = bm25_search(&root, &conn, "validate_token");
    assert!(!hits.is_empty(), "BM25 finds a known fn");

    let report = result.verification.expect("verification ran");
    assert!(
        report.checks.iter().all(|c| c.status != CheckStatus::Fail),
        "no Fail checks: {:?}",
        report
            .checks
            .iter()
            .filter(|c| c.status == CheckStatus::Fail)
            .map(|c| c.check_id.clone())
            .collect::<Vec<_>>()
    );
    assert_ne!(report.overall_status, VerificationStatus::Fail);
}

/// Guide test 2 — incremental: modify one file (new commit, the
/// `maybe_reindex` trigger) → new entity present, < 5s.
#[test]
fn test2_incremental_reindex() {
    let root = project(
        "incr",
        &[
            ("src/a.rs", "pub fn alpha() -> bool { true }\n"),
            ("src/b.rs", "pub fn beta() -> bool { crate::a::alpha() }\n"),
        ],
    );
    let git = |args: &[&str]| {
        let status = std::process::Command::new("git")
            .args(args)
            .current_dir(&root)
            .status()
            .unwrap();
        assert!(status.success(), "git {args:?} failed");
    };
    git(&["init", "-q"]);
    git(&["add", "-A"]);
    git(&[
        "-c",
        "user.email=t@example.com",
        "-c",
        "user.name=Tester",
        "commit",
        "-qm",
        "init",
    ]);
    run_full(&root, true);
    {
        let conn = open_db(&root);
        assert_eq!(
            count(
                &conn,
                "SELECT COUNT(*) FROM code_entities WHERE name = 'alpha'"
            ),
            1
        );
    }

    std::fs::write(
        root.join("src/a.rs"),
        "pub fn alpha() -> bool { true }\npub fn brand_new_helper() {}\n",
    )
    .unwrap();
    git(&["add", "-A"]);
    git(&[
        "-c",
        "user.email=t@example.com",
        "-c",
        "user.name=Tester",
        "commit",
        "-qm",
        "add helper",
    ]);

    let start = Instant::now();
    let conn = open_db(&root);
    let outcome = maybe_reindex(
        &root,
        conn,
        1,
        true,
        &KnowledgeConfig::default(),
        noop_progress(),
        None,
        Some(1.0),
    )
    .unwrap();
    let elapsed = start.elapsed();
    assert!(outcome.is_some(), "new commit triggers incremental reindex");
    assert!(elapsed.as_secs() < 5, "incremental took {elapsed:?}");
    let conn = open_db(&root);
    assert_eq!(
        count(
            &conn,
            "SELECT COUNT(*) FROM code_entities WHERE name = 'brand_new_helper'"
        ),
        1
    );
}

/// Guide test 3 — embeddings unavailable: stage 7 Warn/Skipped,
/// V4 Warn, overall status is not Fail.
#[test]
fn test3_embeddings_unavailable_degrades() {
    let root = project(
        "noembed",
        &[(
            "src/lib.rs",
            "pub fn validate(x: i32) -> bool { x > 0 }\n\
             pub fn authenticate(x: i32) -> bool { validate(x) }\n",
        )],
    );
    let result = run_full(&root, true);
    let stage7 = result.stages.iter().find(|s| s.stage_number == 7).unwrap();
    assert!(
        matches!(stage7.status, StageStatus::Skipped | StageStatus::Warn),
        "stage 7 degrades, got {:?}",
        stage7.status
    );
    let report = result.verification.expect("verification ran");
    let v4 = report.checks.iter().find(|c| c.check_id == "V4").unwrap();
    assert_eq!(v4.status, CheckStatus::Warn);
    assert_ne!(report.overall_status, VerificationStatus::Fail);
}

/// Guide test 4 — BM25 corruption: garbage in the Tantivy dir
/// before the run; `bm25_step` deletes and retries once, the
/// run completes and the index is queryable afterwards.
#[test]
fn test4_bm25_corruption_recovers() {
    let root = project(
        "corrupt",
        &[(
            "src/lib.rs",
            "pub fn validate_token(token: &str) -> bool { !token.is_empty() }\n\
             pub fn authenticate(token: &str) -> bool { validate_token(token) }\n",
        )],
    );
    let dir = root.join(knowledge::SEARCH_INDEX_REL_PATH);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("meta.json"), b"this is not tantivy metadata").unwrap();
    std::fs::write(dir.join("garbage.seg"), b"junkjunkjunk").unwrap();

    let result = run_full(&root, true);
    let bm25 = result.bm25.expect("BM25 recovered after corruption");
    assert!(bm25.documents > 0);
    let conn = open_db(&root);
    let hits = bm25_search(&root, &conn, "validate_token");
    assert!(!hits.is_empty(), "index queryable after recovery");
}
