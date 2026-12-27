//! Sub-phase 1.2 integration tests (guide tests 10–14 + perf smoke).

#![allow(clippy::unwrap_used, clippy::panic)]

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use agent_core::db;
use knowledge::coordinator::{run_index, IndexMode, IndexResult};

fn temp_project(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "knowledge-indexer-{tag}-{}-{}",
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

fn db_path(dir: &Path) -> PathBuf {
    dir.join("index.db")
}

fn run(dir: &Path, mode: IndexMode, workers: usize) -> IndexResult {
    let conn = db::open(&db_path(dir)).unwrap();
    run_index(dir, conn, mode, workers, &[], Arc::new(|_| {})).unwrap()
}

fn query(dir: &Path, sql: &str) -> Vec<(String, String, i64, i64)> {
    let conn = db::open(&db_path(dir)).unwrap();
    let mut stmt = conn.prepare(sql).unwrap();
    let rows = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, i64>(3)?,
            ))
        })
        .unwrap();
    rows.map(|r| r.unwrap()).collect()
}

fn entity_count(dir: &Path) -> i64 {
    let conn = db::open(&db_path(dir)).unwrap();
    conn.query_row("SELECT COUNT(*) FROM code_entities", [], |r| r.get(0))
        .unwrap()
}

fn qualified_set(dir: &Path) -> HashSet<String> {
    let conn = db::open(&db_path(dir)).unwrap();
    let mut stmt = conn
        .prepare("SELECT qualified_name FROM code_entities")
        .unwrap();
    let rows = stmt.query_map([], |r| r.get::<_, String>(0)).unwrap();
    rows.map(|r| r.unwrap()).collect()
}

fn two_file_project(tag: &str) -> PathBuf {
    let dir = temp_project(tag);
    write(
        &dir,
        "src/lib.rs",
        "use std::fmt;\n\npub fn a() -> String { fmt::format(format_args!(\"x\")) }\n\npub struct S;\n",
    );
    write(
        &dir,
        "src/auth.py",
        "import hashlib\n\ndef make() -> str:\n    return hashlib.sha256(b'x').hexdigest()\n",
    );
    dir
}

/// Guide test 10: full index populates entities with valid fields.
#[test]
fn full_index_populates_entities() {
    let dir = two_file_project("full");
    let result = run(&dir, IndexMode::Full, 0);
    assert_eq!(result.files_indexed, 2);
    assert!(
        result.entities_extracted >= 3,
        "got {}",
        result.entities_extracted
    );
    assert!(
        result.edges_extracted >= 2,
        "imports/calls recorded: {}",
        result.edges_extracted
    );

    let conn = db::open(&db_path(&dir)).unwrap();
    let rows: Vec<(String, String)> = {
        let mut stmt = conn
            .prepare("SELECT name, qualified_name FROM code_entities")
            .unwrap();
        let mapped = stmt
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
            .unwrap();
        mapped.map(|r| r.unwrap()).collect()
    };
    assert!(rows.len() >= 3);
    for (name, qualified) in &rows {
        assert!(!name.is_empty());
        assert!(!qualified.is_empty());
    }
    let conn = db::open(&db_path(&dir)).unwrap();
    let bad: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM code_entities WHERE signature = '' OR line_start > line_end \
             OR length(body_hash) != 64",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(bad, 0);
    fs::remove_dir_all(dir).ok();
}

/// Guide test 11: incremental reindex after one file change touches only it.
#[test]
fn incremental_reindex_touches_only_changed_file() {
    let dir = two_file_project("incr");
    run(&dir, IndexMode::Full, 0);
    let before = query(
        &dir,
        "SELECT entity_id, qualified_name, line_start, line_end FROM code_entities \
         WHERE file_path LIKE '%auth.py'",
    );

    write(
        &dir,
        "src/lib.rs",
        "pub fn a2() {}\npub fn a() -> String { String::new() }\npub struct S;\n",
    );
    let result = run(&dir, IndexMode::Incremental, 0);
    assert_eq!(
        result.files_indexed, 1,
        "only the changed file re-extracted"
    );
    assert_eq!(result.files_skipped_unchanged, 1);

    let after = query(
        &dir,
        "SELECT entity_id, qualified_name, line_start, line_end FROM code_entities \
         WHERE file_path LIKE '%auth.py'",
    );
    assert_eq!(before, after, "unchanged file keeps identical entity rows");
    let has_new: i64 = {
        let conn = db::open(&db_path(&dir)).unwrap();
        conn.query_row(
            "SELECT COUNT(*) FROM code_entities WHERE name = 'a2'",
            [],
            |r| r.get(0),
        )
        .unwrap()
    };
    assert_eq!(has_new, 1);
    fs::remove_dir_all(dir).ok();
}

/// Guide test 12: full reindex is idempotent in counts and qualified names.
#[test]
fn full_reindex_is_idempotent() {
    let dir = two_file_project("idem");
    run(&dir, IndexMode::Full, 0);
    let (count1, names1) = (entity_count(&dir), qualified_set(&dir));
    run(&dir, IndexMode::Full, 0);
    assert_eq!(entity_count(&dir), count1);
    assert_eq!(qualified_set(&dir), names1);
    fs::remove_dir_all(dir).ok();
}

/// Guide test 13: parallel extraction matches serial extraction.
#[test]
fn parallel_matches_serial() {
    let dir = two_file_project("par");
    run(&dir, IndexMode::Full, 1);
    let serial = qualified_set(&dir);
    let _ = fs::remove_file(db_path(&dir));
    let _ = fs::remove_file(db_path(&dir).with_extension("db-wal"));
    let _ = fs::remove_file(db_path(&dir).with_extension("db-shm"));
    run(&dir, IndexMode::Full, 8);
    assert_eq!(qualified_set(&dir), serial);
    fs::remove_dir_all(dir).ok();
}

/// Guide test 14 (adapted): a binary file among sources cannot break the
/// run — it is indexed as zero entities; valid files are unaffected.
/// (Read/parse failures feed files_skipped_error; binary content parses
/// to an empty outcome by design in 1.1.)
#[test]
fn binary_file_does_not_break_indexing() {
    let dir = temp_project("binary");
    write(&dir, "src/lib.rs", "pub fn ok() {}\n");
    fs::write(dir.join("src/blob.rs"), vec![0xFFu8; 4096]).unwrap();
    let result = run(&dir, IndexMode::Full, 0);
    assert!(result.files_indexed >= 1);
    assert!(entity_count(&dir) >= 1);
    let conn = db::open(&db_path(&dir)).unwrap();
    let blob_count: i64 = conn
        .query_row(
            "SELECT entity_count FROM file_index_cache WHERE file_path LIKE '%blob.rs'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(blob_count, 0);
    fs::remove_dir_all(dir).ok();
}

/// Perf smoke: full index of this workspace completes well under 10s.
#[test]
fn workspace_index_perf_smoke() {
    let workspace = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let db_file = std::env::temp_dir().join(format!(
        "knowledge-perf-{}-{}.db",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let conn = db::open(&db_file).unwrap();
    let result = run_index(&workspace, conn, IndexMode::Full, 0, &[], Arc::new(|_| {})).unwrap();
    assert!(
        result.entities_extracted >= 100,
        "workspace should yield >=100 entities, got {}",
        result.entities_extracted
    );
    assert!(
        result.duration_ms < 10_000,
        "workspace index took {}ms (>= 10s budget)",
        result.duration_ms
    );
    eprintln!(
        "perf: {} entities, {} files, {}ms",
        result.entities_extracted, result.files_indexed, result.duration_ms
    );
    let _ = fs::remove_file(&db_file);
    let _ = fs::remove_file(db_file.with_extension("db-wal"));
    let _ = fs::remove_file(db_file.with_extension("db-shm"));
}
