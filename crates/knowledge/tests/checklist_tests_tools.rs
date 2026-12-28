//! Phase 1 Complete Checklist harness (part 3): incremental
//! reindex (§2.7), GCD read-tool tiers (§6.3, §8.2-8.6), and
//! get_file/ReadCache levels (§6.4, §8.4, §9.3-9.5). Split
//! from checklist_tests.rs to respect the 400-line file rule.
#![allow(clippy::unwrap_used, clippy::panic)]

use agent_core::config::KnowledgeConfig;
use agent_core::db;
use knowledge::coordinator::{run_index, IndexMode, PipelineProgress};
use knowledge::embed::EmbeddingService;
use knowledge::read_tools::{get_entity, get_file, GetEntityOutcome};
use knowledge::readcache::ReadCache;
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

/// §2.7 — incremental adds exactly one entity, < 10s.
#[test]
fn s27_incremental_plus_one() {
    let root = project(
        "incr1",
        &[("src/a.rs", "pub fn alpha() -> bool { true }\n")],
    );
    let git = |args: &[&str]| {
        assert!(
            std::process::Command::new("git")
                .args(args)
                .current_dir(&root)
                .status()
                .unwrap()
                .success(),
            "git {args:?}"
        );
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
    run_with(&root, "agent.db", None);
    let count = |root: &Path| -> i64 {
        open_db(root, "agent.db")
            .query_row("SELECT COUNT(*) FROM code_entities", [], |r| r.get(0))
            .unwrap()
    };
    let before = count(&root);
    std::fs::write(
        root.join("src/a.rs"),
        "pub fn alpha() -> bool { true }\npub fn brand_new() {}\n",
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
        "add",
    ]);
    let start = Instant::now();
    let outcome = knowledge::coordinator::maybe_reindex(
        &root,
        open_db(&root, "agent.db"),
        1,
        true,
        &KnowledgeConfig::default(),
        noop(),
        None,
        Some(1.0),
    )
    .unwrap();
    assert!(outcome.is_some());
    assert!(start.elapsed().as_secs() < 10, "incremental < 10s");
    assert_eq!(count(&root), before + 1, "exactly one new entity");
}

/// §6.3/§8.2/§8.3/§8.5/§8.6 — GCD tiers on read tools.
#[test]
fn s63_gcd_read_tools() {
    let root = project(
        "gcd",
        &[(
            "src/lib.rs",
            "/// Validates a token.\n/// Returns true when non-empty.\npub fn validate_token(t: &str) -> bool { !t.is_empty() }\n\n\
             #[test]\nfn token_test() { assert!(validate_token(\"x\")); }\n",
        )],
    );
    run_with(&root, "agent.db", None);
    let conn = open_db(&root, "agent.db");
    let detail =
        |name: &str, body: bool| match get_entity(&conn, &root, name, None, body, None).unwrap() {
            GetEntityOutcome::One(d) => *d,
            other => panic!("expected One, got {other:?}"),
        };
    let tier1 = detail("validate_token", false);
    assert!(tier1.body.is_none(), "Tier 1 has no body");
    assert!(!tier1.signature.is_empty());
    let tier2 = detail("validate_token", true);
    let body = tier2.body.expect("Tier 2 body");
    assert!(
        body.contains("/// Validates a token."),
        "doc lines included (§8.5)"
    );
    assert!(body.contains("pub fn validate_token"), "signature in body");
    assert!(!tier2.body_stale, "fresh body (§6.3/§8.6)");
    let test_fn = detail("token_test", true);
    assert!(
        test_fn.body.expect("test body").contains("#[test]"),
        "attribute line included (§8.5)"
    );
}

/// §6.4/§8.4 get_file levels + §9.3-9.5 ReadCache behavior.
#[test]
fn s64_get_file_and_s9_readcache() {
    let mut big = String::from("pub fn pad() -> i32 { 0 }\n");
    for i in 0..80 {
        big.push_str(&format!("// filler line {i}\n"));
    }
    big.push_str("pub fn tail() -> i32 { 1 }\n");
    let root = project("big", &[("src/big.rs", &big)]);
    run_with(&root, "agent.db", None);
    let conn = open_db(&root, "agent.db");
    let cache = ReadCache::new(&conn, "sess-check", &root).unwrap();

    let summary = get_file(&conn, &cache, "src/big.rs", false, None, 5000).unwrap();
    assert!(
        summary.content.contains("pub fn pad"),
        "summary first lines"
    );
    assert!(
        summary.content.contains("tail"),
        "summary signatures (§8.4)"
    );
    let full = get_file(&conn, &cache, "src/big.rs", true, None, 5000).unwrap();
    assert_eq!(full.content.trim(), big.trim(), "full content exact");
    assert!(summary.content.len() < full.content.len());
    let ranged = get_file(&conn, &cache, "src/big.rs", false, Some((1, 10)), 5000).unwrap();
    assert_eq!(ranged.content.lines().count(), 10, "exactly 10 lines");
    assert!(!summary.hash.is_empty(), "§8.6 file_hash present");

    // §9.3: external edit detected on next read; §9.4 previous hash kept.
    cache.flush(&conn).unwrap();
    let before: String = conn
        .query_row(
            "SELECT content_hash FROM read_cache ORDER BY rowid DESC LIMIT 1",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let mut edited = big.clone();
    edited.push_str("// appended externally\n");
    std::fs::write(root.join("src/big.rs"), &edited).unwrap();
    let reread = get_file(&conn, &cache, "src/big.rs", true, None, 5000).unwrap();
    assert!(
        reread.content.contains("appended externally"),
        "stale detected, new content"
    );
    // §9.4: previous_hash retained in-memory for EIL (by design it
    // is not a persisted column); the persisted hash updates at flush.
    assert_eq!(
        cache.previous_hash("src/big.rs").as_deref(),
        Some(before.as_str()),
        "previous_hash retained after stale delivery"
    );
    cache.flush(&conn).unwrap();
    let new_hash: String = conn
        .query_row(
            "SELECT content_hash FROM read_cache ORDER BY rowid DESC LIMIT 1",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_ne!(new_hash, before);

    // §9.5: distinct sessions coexist, queryable by session.
    let other = ReadCache::new(&conn, "sess-other", &root).unwrap();
    // read_cache is keyed by file_path (1.9 design): a second session
    // overwrites the same file's row, while distinct files retain
    // per-session rows side by side.
    std::fs::write(root.join("src/small.rs"), "pub fn small() {}\n").unwrap();
    let _ = get_file(&conn, &other, "src/small.rs", true, None, 5000).unwrap();
    other.flush(&conn).unwrap();
    cache.flush(&conn).unwrap();
    let sessions: i64 = conn
        .query_row(
            "SELECT COUNT(DISTINCT session_id) FROM read_cache",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert!(sessions >= 2, "both sessions present: {sessions}");
}
