//! Sub-phase 1.9 ReadCache guide tests: first read, stat hit,
//! mtime-only touch, content change, deletion, LRU eviction,
//! session resume, and concurrent exactly-once reads.
#![allow(clippy::unwrap_used, clippy::panic)]

use knowledge::detector;
use knowledge::readcache::{ReadCache, ReadCacheError};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

fn setup(tag: &str) -> (PathBuf, PathBuf) {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = std::env::temp_dir().join(format!(
        "agent-readcache19-{tag}-{}-{nanos}",
        std::process::id()
    ));
    fs::create_dir_all(root.join("src")).unwrap();
    let db_path = root.join("index.db");
    let conn = agent_core::db::open(&db_path).unwrap();
    drop(conn);
    (root, db_path)
}

fn open(db_path: &Path) -> rusqlite::Connection {
    agent_core::db::open(db_path).unwrap()
}

fn write(root: &Path, rel: &str, content: &str) {
    fs::write(root.join(rel), content).unwrap();
}

/// Guide 1: first read — one disk read, raw-bytes SHA-256 hash parity
/// with the indexer, stat columns persisted at flush (lazy policy).
#[test]
fn first_read_hashes_raw_bytes_and_flushes_stat() {
    let (root, db) = setup("g1");
    let content = "pub fn one() -> i32 { 1 }\n";
    write(&root, "src/a.rs", content);
    let conn = open(&db);
    let cache = ReadCache::new(&conn, "sess-g1", &root).unwrap();

    let read = cache.read_text(&conn, "src/a.rs").unwrap();
    assert_eq!(cache.disk_reads(), 1);
    assert_eq!(read.hash, detector::file_hash(content.as_bytes()));
    assert!(!read.is_stale);
    assert_eq!(read.content.as_str(), content);

    let rows: i64 = conn
        .query_row("SELECT COUNT(*) FROM read_cache", [], |r| r.get(0))
        .unwrap();
    assert_eq!(rows, 0, "lazy flush: nothing persisted before flush()");

    cache.flush(&conn).unwrap();
    let (hash, stat_size, stale): (String, i64, i64) = conn
        .query_row(
            "SELECT content_hash, stat_size, is_stale FROM read_cache
             WHERE file_path = 'src/a.rs'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap();
    assert_eq!(hash, read.hash);
    assert_eq!(stat_size, content.len() as i64);
    assert_eq!(stale, 0);
    drop(conn);
    fs::remove_dir_all(&root).ok();
}

/// Guide 2: second access is a stat hit — no disk read, access time
/// refreshed.
#[test]
fn second_access_is_stat_hit_and_refreshes_access() {
    let (root, db) = setup("g2");
    write(&root, "src/a.rs", "pub fn two() -> i32 { 2 }\n");
    let conn = open(&db);
    let cache = ReadCache::new(&conn, "sess-g2", &root).unwrap();

    cache.read_text(&conn, "src/a.rs").unwrap();
    let t1 = cache.last_accessed_at("src/a.rs").unwrap();
    std::thread::sleep(Duration::from_millis(20));
    let second = cache.read_text(&conn, "src/a.rs").unwrap();
    assert!(!second.is_stale);
    assert_eq!(cache.disk_reads(), 1, "stat hit must not touch disk");
    let t2 = cache.last_accessed_at("src/a.rs").unwrap();
    assert!(t2 > t1, "access must be refreshed on a stat hit");
    assert!(cache.has_content("src/a.rs"));
    drop(conn);
    fs::remove_dir_all(&root).ok();
}

/// Guide 3: mtime-only touch — hash stage, same content, stat
/// refreshed, not stale; the following read is a stat hit again.
#[test]
fn mtime_touch_goes_to_hash_stage_and_refreshes_stat() {
    let (root, db) = setup("g3");
    write(&root, "src/a.rs", "pub fn three() -> i32 { 3 }\n");
    let conn = open(&db);
    let cache = ReadCache::new(&conn, "sess-g3", &root).unwrap();
    let first = cache.read_text(&conn, "src/a.rs").unwrap();

    let file = fs::File::options()
        .write(true)
        .open(root.join("src/a.rs"))
        .unwrap();
    file.set_modified(SystemTime::now() + Duration::from_secs(60))
        .unwrap();
    drop(file);

    let touched = cache.read_text(&conn, "src/a.rs").unwrap();
    assert_eq!(cache.disk_reads(), 2, "stat moved → hash stage reads disk");
    assert!(!touched.is_stale, "identical content is not stale");
    assert_eq!(touched.hash, first.hash);
    assert!(!cache.entry_is_stale("src/a.rs"));

    cache.read_text(&conn, "src/a.rs").unwrap();
    assert_eq!(cache.disk_reads(), 2, "refreshed stat → stat hit again");
    drop(conn);
    fs::remove_dir_all(&root).ok();
}

/// Guide 4: content change — stale delivered once with new content,
/// previous_hash retained, cleared on the next clean access.
#[test]
fn content_change_delivers_stale_once_and_retains_previous_hash() {
    let (root, db) = setup("g4");
    let v1 = "pub fn four() -> i32 { 4 }\n";
    let v2 = "pub fn four() -> i32 { 44 } // changed\n";
    write(&root, "src/a.rs", v1);
    let conn = open(&db);
    let cache = ReadCache::new(&conn, "sess-g4", &root).unwrap();
    let first = cache.read_text(&conn, "src/a.rs").unwrap();

    write(&root, "src/a.rs", v2);
    let changed = cache.read_text(&conn, "src/a.rs").unwrap();
    assert!(changed.is_stale, "detection read must deliver is_stale");
    assert_eq!(changed.content.as_str(), v2);
    assert_ne!(changed.hash, first.hash);
    assert_eq!(cache.previous_hash("src/a.rs"), Some(first.hash.clone()));
    assert_eq!(cache.entry_hash("src/a.rs"), Some(changed.hash.clone()));
    assert!(
        !cache.entry_is_stale("src/a.rs"),
        "detection read delivers stale once and clears the entry flag"
    );

    let again = cache.read_text(&conn, "src/a.rs").unwrap();
    assert!(!again.is_stale, "stale is delivered once");
    assert!(!cache.entry_is_stale("src/a.rs"));
    assert_eq!(
        cache.previous_hash("src/a.rs"),
        Some(first.hash),
        "previous_hash is retained for EIL"
    );
    drop(conn);
    fs::remove_dir_all(&root).ok();
}

/// Guide 6: deletion — read errors NotFound, entry stale, content
/// dropped, hash retained.
#[test]
fn deletion_marks_stale_drops_content_and_errors() {
    let (root, db) = setup("g6");
    write(&root, "src/a.rs", "pub fn six() -> i32 { 6 }\n");
    let conn = open(&db);
    let cache = ReadCache::new(&conn, "sess-g6", &root).unwrap();
    let first = cache.read_text(&conn, "src/a.rs").unwrap();

    fs::remove_file(root.join("src/a.rs")).unwrap();
    let err = cache.read_text(&conn, "src/a.rs").unwrap_err();
    assert!(
        matches!(&err, ReadCacheError::Io(e) if e.kind() == std::io::ErrorKind::NotFound),
        "expected Io(NotFound), got {err:?}"
    );
    assert!(cache.entry_is_stale("src/a.rs"));
    assert!(!cache.has_content("src/a.rs"));
    assert_eq!(cache.entry_hash("src/a.rs"), Some(first.hash));
    drop(conn);
    fs::remove_dir_all(&root).ok();
}

/// Guide 10: LRU eviction under a tiny budget — content evicted
/// least-recently-accessed first, metadata (hash) retained,
/// transparent re-read.
#[test]
fn lru_evicts_content_but_retains_metadata() {
    let (root, db) = setup("g10");
    let a_content = "a".repeat(100) + "\n";
    let b_content = "b".repeat(100) + "\n";
    write(&root, "src/a.rs", &a_content);
    write(&root, "src/b.rs", &b_content);
    let conn = open(&db);
    let cache = ReadCache::new(&conn, "sess-g10", &root)
        .unwrap()
        .with_max_memory_bytes(150);

    let a = cache.read_text(&conn, "src/a.rs").unwrap();
    assert!(cache.has_content("src/a.rs"));
    let b = cache.read_text(&conn, "src/b.rs").unwrap();
    // 101 + 101 > 150 → a (least recently accessed) evicted.
    assert!(!cache.has_content("src/a.rs"), "LRU must evict a's content");
    assert!(cache.has_content("src/b.rs"));
    assert_eq!(cache.entry_hash("src/a.rs"), Some(a.hash.clone()));
    assert_eq!(cache.disk_reads(), 2);

    // Transparent re-read of the evicted entry.
    let a2 = cache.read_text(&conn, "src/a.rs").unwrap();
    assert_eq!(a2.content.as_str(), a_content);
    assert_eq!(cache.disk_reads(), 3);
    assert!(cache.has_content("src/a.rs"));
    assert!(!cache.has_content("src/b.rs"), "now b is the LRU victim");
    assert_eq!(cache.entry_hash("src/b.rs"), Some(b.hash));
    drop(conn);
    fs::remove_dir_all(&root).ok();
}

/// Guide 11: resume — flushed state restores with content=None;
/// a file changed while down is stale, an unchanged file is not.
#[test]
fn resume_restores_metadata_and_flags_changed_while_down() {
    let (root, db) = setup("g11");
    write(&root, "src/a.rs", "pub fn a11() -> i32 { 1 }\n");
    write(&root, "src/b.rs", "pub fn b11() -> i32 { 2 }\n");
    let conn = open(&db);
    {
        let cache = ReadCache::new(&conn, "sess-g11", &root).unwrap();
        cache.read_text(&conn, "src/a.rs").unwrap();
        cache.read_text(&conn, "src/b.rs").unwrap();
        cache.flush(&conn).unwrap();
    }
    write(
        &root,
        "src/b.rs",
        "pub fn b11() -> i32 { 22 } // changed while down\n",
    );

    let cache = ReadCache::new(&conn, "sess-g11", &root).unwrap();
    assert_eq!(cache.cached_len(), 2);
    assert!(!cache.has_content("src/a.rs"), "restored content is lazy");
    assert!(!cache.entry_is_stale("src/a.rs"), "unchanged while down");
    assert!(cache.entry_is_stale("src/b.rs"), "changed while down");

    let a = cache.read_text(&conn, "src/a.rs").unwrap();
    assert_eq!(a.content.as_str(), "pub fn a11() -> i32 { 1 }\n");
    assert!(!a.is_stale);
    assert_eq!(cache.disk_reads(), 1, "content-None restore re-reads once");
    drop(conn);
    fs::remove_dir_all(&root).ok();
}

/// Guide 12: 10 concurrent readers of one file — exactly one disk
/// read, all share the same content Arc.
#[test]
fn concurrent_readers_share_one_disk_read() {
    let (root, db) = setup("g12");
    write(&root, "src/a.rs", "pub fn twelve() -> i32 { 12 }\n");
    let conn = open(&db);
    let cache = Arc::new(ReadCache::new(&conn, "sess-g12", &root).unwrap());
    drop(conn);

    let mut handles = Vec::new();
    for _ in 0..10 {
        let cache = Arc::clone(&cache);
        let db = db.clone();
        handles.push(std::thread::spawn(move || {
            let conn = open(&db);
            cache.read_text(&conn, "src/a.rs").unwrap()
        }));
    }
    let results: Vec<_> = handles.into_iter().map(|h| h.join().unwrap()).collect();
    assert_eq!(
        cache.disk_reads(),
        1,
        "exactly-once disk read under concurrency"
    );
    let first = &results[0].content;
    for r in &results[1..] {
        assert!(Arc::ptr_eq(first, &r.content), "all readers share one Arc");
        assert_eq!(r.hash, results[0].hash);
    }
    fs::remove_dir_all(&root).ok();
}
