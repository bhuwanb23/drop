//! Sub-phase 1.10 guide tests: 6 (FK BFS query <1ms), 11 (Django
//! ORM linking), 13 (live SQLite probe reconciliation).
#![allow(clippy::unwrap_used, clippy::panic)]

use agent_core::db;
use knowledge::coordinator::{run_index, IndexMode};
use knowledge::sami::{build_schema_graph, foreign_keys_referencing};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

fn setup(tag: &str) -> (PathBuf, PathBuf) {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root =
        std::env::temp_dir().join(format!("agent-sami-p-{tag}-{}-{nanos}", std::process::id()));
    fs::create_dir_all(root.join("migrations")).unwrap();
    let db_path = root.join("index.db");
    (root, db_path)
}

/// Guide 6: FK-referencing query returns all 15 FKs pointing at the
/// most-referenced table in under 1ms (index-backed).
#[test]
fn fk_bfs_query_correct_and_fast() {
    let (root, db_path) = setup("g6");
    let mut sql = String::from("CREATE TABLE t0 (id INTEGER PRIMARY KEY);\n");
    for i in 1..20 {
        sql.push_str(&format!("CREATE TABLE t{i} (id INTEGER PRIMARY KEY"));
        if i <= 15 {
            sql.push_str(", ref_id INTEGER REFERENCES t0(id) ON DELETE CASCADE");
        }
        sql.push_str(");\n");
    }
    fs::write(root.join("migrations/0001_init.sql"), sql).unwrap();
    let conn = db::open(&db_path).unwrap();
    let stats = build_schema_graph(&root, &conn, "test").unwrap();
    assert_eq!(stats.tables, 20);
    assert_eq!(stats.foreign_keys, 15);

    let t0_id: String = conn
        .query_row(
            "SELECT table_id FROM schema_tables WHERE name = 't0'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    // Warm-up call (page cache), then the timed one.
    let warmed = foreign_keys_referencing(&conn, &t0_id).unwrap();
    assert_eq!(warmed.len(), 15);
    let started = Instant::now();
    let fks = foreign_keys_referencing(&conn, &t0_id).unwrap();
    let elapsed = started.elapsed();
    assert_eq!(fks.len(), 15, "all FKs referencing t0");
    assert!(fks.iter().all(|f| f.ref_table_name == "t0"));
    assert!(
        elapsed < Duration::from_millis(1),
        "FK BFS query must be <1ms, took {elapsed:?}"
    );
    drop(conn);
    fs::remove_dir_all(&root).ok();
}

/// Guide 13: live SQLite probe — matching schema reconciles clean
/// (applied_at stamped, row estimate filled); a live-only column
/// then flags drift on the table.
#[test]
fn live_probe_reconciles_and_flags_drift() {
    let (root, db_path) = setup("g13");
    fs::write(
        root.join("migrations/0001_init.sql"),
        "CREATE TABLE users (id INTEGER PRIMARY KEY, name TEXT NOT NULL);\n",
    )
    .unwrap();
    let live_path = root.join("live.db");
    {
        let live = rusqlite::Connection::open(&live_path).unwrap();
        live.execute_batch(
            "CREATE TABLE users (id INTEGER PRIMARY KEY, name TEXT NOT NULL);
             INSERT INTO users VALUES (1, 'a'), (2, 'b'), (3, 'c');",
        )
        .unwrap();
    }
    let url = live_path.display().to_string().replace('\\', "/");
    fs::write(root.join(".env"), format!("DATABASE_URL=sqlite:///{url}\n")).unwrap();

    let conn = db::open(&db_path).unwrap();
    let stats = build_schema_graph(&root, &conn, "test").unwrap();
    assert!(stats.probed, "probe must run against the live DB");
    assert_eq!(stats.drift_tables, 0);
    let (estimate, drift, applied): (i64, i64, Option<i64>) = conn
        .query_row(
            "SELECT t.row_count_estimate, t.has_drift, m.applied_at
             FROM schema_tables t, schema_migrations m WHERE t.name = 'users'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap();
    assert_eq!(estimate, 3, "row estimate from live COUNT(*)");
    assert_eq!(drift, 0);
    assert!(applied.is_some(), "migration stamped applied");

    // Drift: live DB gains a column the migrations don't know.
    {
        let live = rusqlite::Connection::open(&live_path).unwrap();
        live.execute_batch("ALTER TABLE users ADD COLUMN email TEXT;")
            .unwrap();
    }
    let stats = build_schema_graph(&root, &conn, "test").unwrap();
    assert!(stats.probed);
    assert!(stats.drift_tables >= 1, "drift must be detected");
    let drift: i64 = conn
        .query_row(
            "SELECT has_drift FROM schema_tables WHERE name = 'users'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(drift, 1, "users flagged has_drift");
    drop(conn);
    fs::remove_dir_all(&root).ok();
}

/// Guide 11: Django model with `class Meta: db_table` links to the
/// custom table via a Migrates edge.
#[test]
fn django_orm_model_links_to_table() {
    let (root, db_path) = setup("g11");
    fs::create_dir_all(root.join("myapp")).unwrap();
    fs::write(
        root.join("myapp/models.py"),
        "from django.db import models\n\n\n\
         class User(models.Model):\n    \
         name = models.CharField(max_length=100)\n\n    \
         class Meta:\n        \
         db_table = 'custom_users'\n",
    )
    .unwrap();
    fs::write(
        root.join("migrations/0001_init.sql"),
        "CREATE TABLE custom_users (id INTEGER PRIMARY KEY, name TEXT);\n",
    )
    .unwrap();
    // Index the Python first so code_entities has the User class.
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
    let conn = db::open(&db_path).unwrap();
    let stats = build_schema_graph(&root, &conn, "test").unwrap();
    assert!(stats.orm_models >= 1, "at least the User model links");
    let linked: Vec<String> = {
        let mut stmt = conn
            .prepare(
                "SELECT e.to_qualified_name FROM entity_edges e \
                 JOIN code_entities c ON c.entity_id = e.from_entity_id \
                 WHERE e.edge_type = 'Migrates' AND c.name = 'User'",
            )
            .unwrap();
        let rows = stmt.query_map([], |r| r.get::<_, String>(0)).unwrap();
        rows.map(|r| r.unwrap()).collect()
    };
    assert_eq!(linked, vec!["custom_users".to_string()]);
    let _: &Path = &root;
    drop(conn);
    fs::remove_dir_all(&root).ok();
}
