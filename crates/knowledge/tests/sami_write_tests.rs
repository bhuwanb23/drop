//! Sub-phase 1.10 writer guide tests: 2 (CREATE TABLE → rows),
//! 10 (lock risk), 12 (stable IDs across rebuilds).
#![allow(clippy::unwrap_used, clippy::panic)]

use agent_core::db;
use knowledge::sami::build_schema_graph;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

fn setup(tag: &str) -> (PathBuf, PathBuf) {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root =
        std::env::temp_dir().join(format!("agent-sami-w-{tag}-{}-{nanos}", std::process::id()));
    fs::create_dir_all(root.join("migrations")).unwrap();
    let db_path = root.join("index.db");
    (root, db_path)
}

fn write_mig(root: &Path, name: &str, sql: &str) {
    fs::write(root.join("migrations").join(name), sql).unwrap();
}

fn query_all(conn: &rusqlite::Connection, sql: &str) -> Vec<Vec<String>> {
    let mut stmt = conn.prepare(sql).unwrap();
    let cols = stmt.column_count();
    let rows = stmt
        .query_map([], |r| {
            let mut out = Vec::new();
            for i in 0..cols {
                let v = r.get::<_, rusqlite::types::Value>(i)?;
                out.push(match v {
                    rusqlite::types::Value::Null => String::new(),
                    rusqlite::types::Value::Integer(n) => n.to_string(),
                    rusqlite::types::Value::Real(f) => f.to_string(),
                    rusqlite::types::Value::Text(s) => s,
                    rusqlite::types::Value::Blob(b) => String::from_utf8_lossy(&b).into_owned(),
                });
            }
            Ok(out)
        })
        .unwrap();
    rows.map(|r| r.unwrap()).collect()
}

/// Guide 2: CREATE TABLE with PK + inline FK persists correct
/// table/column/constraint rows.
#[test]
fn create_table_persists_rows() {
    let (root, db_path) = setup("g2");
    write_mig(
        &root,
        "0001_init.sql",
        "CREATE TABLE users (id INTEGER PRIMARY KEY, name TEXT NOT NULL);\n\
         CREATE TABLE orders (id INTEGER PRIMARY KEY, user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE);\n",
    );
    let conn = db::open(&db_path).unwrap();
    let stats = build_schema_graph(&root, &conn, "test").unwrap();
    assert_eq!(stats.tables, 2);
    assert_eq!(stats.columns, 4);
    assert_eq!(stats.foreign_keys, 1);
    assert_eq!(stats.primary_keys, 2);

    let tables = query_all(&conn, "SELECT name FROM schema_tables ORDER BY name");
    assert_eq!(
        tables,
        vec![vec!["orders".to_string()], vec!["users".to_string()]]
    );

    let cols = query_all(
        &conn,
        "SELECT c.name, c.data_type, c.nullable, c.position, c.is_primary_key \
         FROM schema_columns c JOIN schema_tables t ON t.table_id = c.table_id \
         WHERE t.name = 'users' ORDER BY c.position",
    );
    assert_eq!(cols.len(), 2);
    assert_eq!(cols[0][0], "id");
    assert_eq!(cols[0][2], "0", "PK column not nullable");
    assert_eq!(cols[0][3], "1");
    assert_eq!(cols[0][4], "1", "id is primary key");
    assert_eq!(cols[1][0], "name");
    assert_eq!(cols[1][2], "0", "name declared NOT NULL");

    let fk = query_all(
        &conn,
        "SELECT sc.constraint_type, sc.cascade_delete, st.name \
         FROM schema_constraints sc \
         JOIN schema_tables st ON st.table_id = sc.ref_table_id \
         WHERE sc.constraint_type = 'FK'",
    );
    assert_eq!(fk.len(), 1);
    assert_eq!(fk[0][1], "CASCADE");
    assert_eq!(fk[0][2], "users", "FK references users table");
    drop(conn);
    fs::remove_dir_all(&root).ok();
}

/// Guide 10: lock risk per file (LOW create / HIGH FK add / LOW
/// concurrent index / HIGH alter type).
#[test]
fn lock_risk_classification() {
    let (root, db_path) = setup("g10");
    write_mig(&root, "0001_a.sql", "CREATE TABLE users (id SERIAL PRIMARY KEY, name TEXT);\nCREATE TABLE orders (id INTEGER PRIMARY KEY, user_id INTEGER);\n");
    write_mig(
        &root,
        "0002_b.sql",
        "ALTER TABLE orders ADD CONSTRAINT fk FOREIGN KEY (user_id) REFERENCES users(id);\n",
    );
    write_mig(
        &root,
        "0003_c.sql",
        "CREATE INDEX CONCURRENTLY idx_email ON users(name);\n",
    );
    write_mig(
        &root,
        "0004_d.sql",
        "ALTER TABLE users ALTER COLUMN name TYPE VARCHAR(500);\n",
    );
    let conn = db::open(&db_path).unwrap();
    build_schema_graph(&root, &conn, "test").unwrap();

    let risks = query_all(
        &conn,
        "SELECT version_string, lock_risk FROM schema_migrations ORDER BY version_order",
    );
    let by_file: Vec<(String, String)> = risks
        .into_iter()
        .map(|r| (r[0].clone(), r[1].clone()))
        .collect();
    assert_eq!(
        by_file,
        vec![
            ("0001_a".to_string(), "LOW".to_string()),
            ("0002_b".to_string(), "HIGH".to_string()),
            ("0003_c".to_string(), "LOW".to_string()),
            ("0004_d".to_string(), "HIGH".to_string()),
        ],
        "guide 10 lock risks"
    );
    drop(conn);
    fs::remove_dir_all(&root).ok();
}

/// Guide 12: building twice yields identical stable IDs.
#[test]
fn stable_ids_across_rebuilds() {
    let (root, db_path) = setup("g12");
    write_mig(
        &root,
        "0001_init.sql",
        "CREATE TABLE users (id INTEGER PRIMARY KEY, email TEXT UNIQUE);\n\
         CREATE TABLE posts (id INTEGER PRIMARY KEY, user_id INTEGER, CONSTRAINT fk_posts_users FOREIGN KEY (user_id) REFERENCES users(id));\n",
    );
    let snapshot = |db: &Path| -> Vec<Vec<String>> {
        let conn = db::open(db).unwrap();
        let mut all = query_all(&conn, "SELECT table_id FROM schema_tables ORDER BY name");
        all.extend(query_all(
            &conn,
            "SELECT column_id FROM schema_columns ORDER BY table_id, position",
        ));
        all.extend(query_all(
            &conn,
            "SELECT constraint_id FROM schema_constraints ORDER BY constraint_id",
        ));
        all
    };
    let conn = db::open(&db_path).unwrap();
    build_schema_graph(&root, &conn, "test").unwrap();
    let first = snapshot(&db_path);
    build_schema_graph(&root, &conn, "test").unwrap();
    let second = snapshot(&db_path);
    assert_eq!(first, second, "IDs must be stable across rebuilds");
    drop(conn);
    fs::remove_dir_all(&root).ok();
}

/// Guide 15: the agent's own `db/schema.sql` composes cleanly —
/// core tables present, FK relationships captured, no crash.
#[test]
fn builds_own_schema_sql() {
    let ws_root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap();
    let schema_sql = ws_root.join("crates/agent-core/src/db/schema.sql");
    assert!(
        schema_sql.is_file(),
        "own schema.sql missing at {}",
        schema_sql.display()
    );
    let (_root, db_path) = setup("g15");
    let conn = db::open(&db_path).unwrap();
    let stats = build_schema_graph(&ws_root, &conn, "test").unwrap();
    assert!(stats.tables >= 20, "own schema tables: {}", stats.tables);
    let ce: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM schema_tables WHERE name = 'code_entities'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(ce, 1, "code_entities in own schema graph");
    let fk: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM schema_constraints sc \
             JOIN schema_tables f ON f.table_id = sc.table_id \
             JOIN schema_tables r ON r.table_id = sc.ref_table_id \
             WHERE sc.constraint_type = 'FK' AND f.name = 'action_trace' AND r.name = 'sessions'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert!(fk >= 1, "action_trace → sessions FK captured ({fk})");
    drop(conn);
}
