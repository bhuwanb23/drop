//! Sub-phase 1.9 guide tests 14 (git-checkout burst → one drain)
//! and 15 (status snapshot counts).
#![allow(clippy::unwrap_used, clippy::panic)]

use agent_core::db;
use knowledge::coordinator::{drain_reindex_queue, run_index, IndexMode};
use knowledge::readcache::{process_events, status_snapshot, ReadCache, WatchEvent};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

fn setup(tag: &str) -> (PathBuf, PathBuf) {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root =
        std::env::temp_dir().join(format!("agent-drain-{tag}-{}-{nanos}", std::process::id()));
    fs::create_dir_all(root.join("src")).unwrap();
    fs::create_dir_all(root.join(".git")).unwrap();
    fs::write(root.join(".git/config"), "").unwrap();
    let db_path = root.join("index.db");
    (root, db_path)
}

fn body_hash(db_path: &Path, name: &str) -> String {
    let conn = db::open(db_path).unwrap();
    conn.query_row(
        "SELECT body_hash FROM code_entities WHERE name = ?1",
        [name],
        |r| r.get(0),
    )
    .unwrap()
}

/// Guide 14: git-checkout simulation — 20 files change, events
/// queue all 20, ONE drain call reindexes incrementally (spot-check
/// an updated body hash). Empty queue drains to `Ok(None)`.
#[test]
fn checkout_burst_drains_as_one_incremental_pass() {
    let (root, db_path) = setup("g14");
    for i in 0..20 {
        fs::write(
            root.join(format!("src/f{i}.rs")),
            format!("pub fn f{i}() -> i32 {{ {i} }}\n"),
        )
        .unwrap();
    }
    run_index(
        &root,
        db::open(&db_path).unwrap(),
        IndexMode::Full,
        0,
        &[],
        None,
        None,
        true,
        &agent_core::config::KnowledgeConfig::default(),
        Arc::new(|_| {}),
    )
    .unwrap();
    let before = body_hash(&db_path, "f7");

    // Simulate the checkout: every file rewritten.
    for i in 0..20 {
        fs::write(
            root.join(format!("src/f{i}.rs")),
            format!("pub fn f{i}() -> i32 {{ {} }}\n", i * 1000),
        )
        .unwrap();
    }

    let conn = db::open(&db_path).unwrap();
    let cache = ReadCache::new(&conn, "sess-g14", &root).unwrap();
    let events: Vec<WatchEvent> = (0..20)
        .map(|i| WatchEvent::FileChanged {
            path: cache.root().join(format!("src/f{i}.rs")),
            metadata_only: false,
        })
        .collect();
    let queue = process_events(&cache, events);
    assert_eq!(queue.len(), 20, "all 20 changed paths queued, deduped");
    drop(cache);
    drop(conn);

    // Empty queue → no-op.
    let none = drain_reindex_queue(
        &root,
        db::open(&db_path).unwrap(),
        &[],
        0,
        true,
        &agent_core::config::KnowledgeConfig::default(),
        Arc::new(|_| {}),
        None,
        None,
    )
    .unwrap();
    assert!(none.is_none());

    let drained = drain_reindex_queue(
        &root,
        db::open(&db_path).unwrap(),
        &queue,
        0,
        true,
        &agent_core::config::KnowledgeConfig::default(),
        Arc::new(|_| {}),
        None,
        None,
    )
    .unwrap();
    assert!(drained.is_some(), "one drain processes the whole batch");
    let after = body_hash(&db_path, "f7");
    assert_ne!(before, after, "f7 body reindexed with new content");
    fs::remove_dir_all(&root).ok();
}

/// Guide 15: status snapshot — 5 cached, 2 stale after events,
/// memory > 0, latest session reported.
#[test]
fn status_snapshot_counts_cached_stale_and_memory() {
    let (root, db_path) = setup("g15");
    for i in 0..5 {
        fs::write(
            root.join(format!("src/s{i}.rs")),
            format!("pub fn s{i}() -> i32 {{ {i} }}\n"),
        )
        .unwrap();
    }
    let conn = db::open(&db_path).unwrap();
    let cache = ReadCache::new(&conn, "sess-g15", &root).unwrap();

    let empty = status_snapshot(&conn, 50).unwrap();
    assert_eq!(empty.session_id, None);
    assert_eq!(empty.files_cached, 0);

    for i in 0..5 {
        cache.read_text(&conn, &format!("src/s{i}.rs")).unwrap();
    }
    cache.flush(&conn).unwrap();

    let snap = status_snapshot(&conn, 50).unwrap();
    assert_eq!(snap.session_id.as_deref(), Some("sess-g15"));
    assert_eq!(snap.files_cached, 5);
    assert_eq!(snap.stale_entries, 0);
    assert!(snap.memory_bytes > 0);
    assert_eq!(snap.max_memory_mb, 50);

    let events: Vec<WatchEvent> = (0..2)
        .map(|i| WatchEvent::FileChanged {
            path: cache.root().join(format!("src/s{i}.rs")),
            metadata_only: false,
        })
        .collect();
    let queue = process_events(&cache, events);
    assert_eq!(queue.len(), 2);
    cache.flush(&conn).unwrap();

    let snap = status_snapshot(&conn, 50).unwrap();
    assert_eq!(snap.files_cached, 5);
    assert_eq!(
        snap.stale_entries, 2,
        "watcher-marked rows persist as stale"
    );
    assert!(snap.memory_bytes > 0);
    drop(conn);
    fs::remove_dir_all(&root).ok();
}
