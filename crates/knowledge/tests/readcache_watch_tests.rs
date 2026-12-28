//! Sub-phase 1.9 watcher guide tests (5, 9, 13) + real-OS smoke.
//! Split from `readcache/watch.rs` to respect the ≤400-line rule.
#![allow(clippy::unwrap_used, clippy::panic)]

use knowledge::readcache::{process_events, start_watcher, Debouncer, ReadCache, WatchEvent};
use std::fs;
use std::path::PathBuf;
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

fn setup(tag: &str) -> (PathBuf, rusqlite::Connection) {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root =
        std::env::temp_dir().join(format!("agent-watch-{tag}-{}-{nanos}", std::process::id()));
    fs::create_dir_all(root.join("src")).unwrap();
    let conn = agent_core::db::open(&root.join("index.db")).unwrap();
    (root, conn)
}

/// Guide 5: simulated Changed → stale immediately, persisted at
/// flush, path queued. Metadata-only → stale but NOT queued.
#[test]
fn simulated_change_marks_stale_and_queues() {
    let (root, conn) = setup("g5");
    fs::write(root.join("src/a.rs"), "pub fn five() -> i32 { 5 }\n").unwrap();
    let cache = ReadCache::new(&conn, "sess-w5", &root).unwrap();
    cache.read_text(&conn, "src/a.rs").unwrap();
    cache.flush(&conn).unwrap();

    let abs = cache.root().join("src/a.rs");
    let queue = process_events(
        &cache,
        vec![WatchEvent::FileChanged {
            path: abs.clone(),
            metadata_only: false,
        }],
    );
    assert!(cache.entry_is_stale("src/a.rs"), "stale immediately");
    assert_eq!(queue, vec![PathBuf::from("src/a.rs")]);
    cache.flush(&conn).unwrap();
    let stale: i64 = conn
        .query_row(
            "SELECT is_stale FROM read_cache WHERE file_path = 'src/a.rs'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(stale, 1, "stale flag persisted at flush");

    // Metadata-only: invalidated but excluded from the queue.
    let cache2 = ReadCache::new(&conn, "sess-w5", &root).unwrap();
    let queue2 = process_events(
        &cache2,
        vec![WatchEvent::FileChanged {
            path: abs,
            metadata_only: true,
        }],
    );
    assert!(cache2.entry_is_stale("src/a.rs"));
    assert!(queue2.is_empty(), "metadata-only must not queue a reindex");
    drop(conn);
    fs::remove_dir_all(&root).ok();
}

/// Guide 9: 50 rapid same-path pushes collapse to one event.
#[test]
fn debouncer_collapses_rapid_same_path_events() {
    let window = Duration::from_millis(500);
    let mut debouncer = Debouncer::new(window);
    let path = PathBuf::from("src/a.rs");
    let t0 = Instant::now();
    for i in 0..50 {
        debouncer.push(
            WatchEvent::FileChanged {
                path: path.clone(),
                metadata_only: false,
            },
            t0 + Duration::from_millis(i * 5),
        );
    }
    assert_eq!(debouncer.pending_len(), 1);
    assert!(
        debouncer
            .flush_ready(t0 + Duration::from_millis(100))
            .is_empty(),
        "not idle yet"
    );
    let flushed = debouncer.flush_ready(t0 + Duration::from_millis(245 + 500));
    assert_eq!(flushed.len(), 1, "exactly one debounced event");
    assert_eq!(debouncer.pending_len(), 0);
}

/// Guide 13: rename — old path stale with content dropped, new
/// path NOT cached, queue contains both paths.
#[test]
fn rename_invalidates_source_queues_both_and_skips_caching_target() {
    let (root, conn) = setup("g13");
    fs::write(root.join("src/old.rs"), "pub fn old13() -> i32 { 13 }\n").unwrap();
    let cache = ReadCache::new(&conn, "sess-w13", &root).unwrap();
    cache.read_text(&conn, "src/old.rs").unwrap();

    let queue = process_events(
        &cache,
        vec![WatchEvent::FileRenamed {
            from: cache.root().join("src/old.rs"),
            to: cache.root().join("src/new.rs"),
        }],
    );
    assert!(cache.entry_is_stale("src/old.rs"));
    assert!(!cache.has_content("src/old.rs"), "source content dropped");
    assert!(
        !cache.is_tracked("src/new.rs"),
        "target deliberately not cached"
    );
    assert_eq!(
        queue,
        vec![PathBuf::from("src/old.rs"), PathBuf::from("src/new.rs")]
    );

    // Excluded trees never queue.
    let queue = process_events(
        &cache,
        vec![WatchEvent::FileChanged {
            path: cache.root().join("target/debug/build.rs"),
            metadata_only: false,
        }],
    );
    assert!(queue.is_empty(), "target/ excluded from reindex queue");
    drop(conn);
    fs::remove_dir_all(&root).ok();
}

/// Real-OS smoke: write a file in a watched temp dir and expect
/// a debounced event within 5s. Skips (passes) if the platform
/// watcher backend is unavailable.
#[test]
fn real_watcher_reports_a_write() {
    let (root, conn) = setup("smoke");
    let cache = Arc::new(ReadCache::new(&conn, "sess-wsmoke", &root).unwrap());
    let watch_root = cache.root().to_path_buf();
    match start_watcher(Arc::clone(&cache), watch_root, Duration::from_millis(100)) {
        Err(e) => {
            eprintln!("watcher backend unavailable, skipping smoke: {e}");
        }
        Ok((handle, rx)) => {
            fs::write(root.join("src/smoke.rs"), "pub fn smoke() {}\n").unwrap();
            let deadline = Instant::now() + Duration::from_secs(5);
            let mut seen = Vec::new();
            while Instant::now() < deadline {
                match rx.recv_timeout(Duration::from_millis(250)) {
                    Ok(event) => seen.push(event),
                    Err(mpsc::RecvTimeoutError::Timeout) => {
                        if seen
                            .iter()
                            .any(|e: &WatchEvent| e.key().to_string_lossy().contains("smoke.rs"))
                        {
                            break;
                        }
                    }
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                }
            }
            assert!(
                seen.iter()
                    .any(|e| e.key().to_string_lossy().contains("smoke.rs")),
                "expected an event mentioning smoke.rs, got {seen:?}"
            );
            assert!(handle.events_processed() >= 1);
            handle.stop();
        }
    }
    drop(conn);
    fs::remove_dir_all(&root).ok();
}
