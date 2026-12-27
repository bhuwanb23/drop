//! SQLite state layer for `.agent/agent.db`.
//!
//! One file holds all persistent state: knowledge graph, sessions, traces,
//! verification records, memory, processes, and caches.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::Connection;

mod migrate;

/// Current schema version. Bump when the schema changes in a breaking way.
pub const SCHEMA_VERSION: i64 = 2;

/// Agent binary version recorded in `_schema_meta`.
pub const AGENT_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Default database path, relative to the project root.
pub const DEFAULT_DB_REL_PATH: &str = ".agent/agent.db";

const SCHEMA_SQL: &str = include_str!("schema.sql");

/// Errors from opening or preparing the database.
#[derive(Debug)]
pub enum DbError {
    Io(std::io::Error),
    Sqlite(rusqlite::Error),
    NewerSchema { found: i64, supported: i64 },
    OlderSchema { found: i64, expected: i64 },
}

impl std::fmt::Display for DbError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DbError::Io(e) => write!(f, "database file error: {e}"),
            DbError::Sqlite(e) => write!(f, "sqlite error: {e}"),
            DbError::NewerSchema { found, supported } => write!(
                f,
                "database schema version {found} is newer than this agent supports ({supported}); upgrade the agent"
            ),
            DbError::OlderSchema { found, expected } => {
                write!(f, "database schema version {found} needs migration to {expected}; migrations are not implemented yet")
            }
        }
    }
}

impl std::error::Error for DbError {}

impl From<std::io::Error> for DbError {
    fn from(e: std::io::Error) -> Self {
        DbError::Io(e)
    }
}

impl From<rusqlite::Error> for DbError {
    fn from(e: rusqlite::Error) -> Self {
        DbError::Sqlite(e)
    }
}

/// Open the database at `path`, apply PRAGMAs, and create or check the schema.
///
/// Creates parent folders as needed. Safe to call on every run.
pub fn open(path: &Path) -> Result<Connection, DbError> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
    }

    log::debug!("Opening database: {}", path.display());
    let conn = Connection::open(path)?;
    apply_pragmas(&conn)?;
    init_schema(&conn)?;
    Ok(conn)
}

/// Open a fresh in-memory database with the full schema. Used by tests and
/// short-lived tooling that does not need persistence.
pub fn open_in_memory() -> Result<Connection, DbError> {
    let conn = Connection::open_in_memory()?;
    apply_pragmas(&conn)?;
    init_schema(&conn)?;
    Ok(conn)
}

/// Open the default database for `project_root`: `<root>/.agent/agent.db`.
pub fn open_project(project_root: &Path) -> Result<(Connection, PathBuf), DbError> {
    let path = project_root.join(DEFAULT_DB_REL_PATH);
    let conn = open(&path)?;
    Ok((conn, path))
}

/// Apply connection PRAGMAs in the required order.
///
/// `page_size` must run before the first table exists. It is a no-op on an
/// existing database. The other pragmas run on every connection.
pub fn apply_pragmas(conn: &Connection) -> Result<(), DbError> {
    conn.execute_batch(
        "PRAGMA page_size = 8192;
         PRAGMA journal_mode = WAL;
         PRAGMA synchronous = NORMAL;
         PRAGMA foreign_keys = ON;
         PRAGMA cache_size = -32000;
         PRAGMA temp_store = MEMORY;",
    )?;
    Ok(())
}

/// Create all tables, indexes, FTS5 tables, and triggers, then check version.
pub fn init_schema(conn: &Connection) -> Result<(), DbError> {
    // Check an existing database before applying the new schema: the new
    // schema has an index on a column that older action_trace tables lack.
    if let Some(version) = existing_version(conn)? {
        if version > SCHEMA_VERSION {
            return Err(DbError::NewerSchema {
                found: version,
                supported: SCHEMA_VERSION,
            });
        }
        if version < SCHEMA_VERSION {
            log::debug!("Migrating database schema from {version} to {SCHEMA_VERSION}");
            migrate::migrate(conn, version)?;
        }
    }

    conn.execute_batch(SCHEMA_SQL)?;

    let now = unix_now();
    conn.execute(
        "INSERT OR IGNORE INTO _schema_meta (id, schema_version, created_at, agent_version)
         VALUES (1, ?1, ?2, ?3)",
        rusqlite::params![SCHEMA_VERSION, now, AGENT_VERSION],
    )?;

    let version: i64 = conn.query_row(
        "SELECT schema_version FROM _schema_meta WHERE id = 1",
        [],
        |row| row.get(0),
    )?;

    if version > SCHEMA_VERSION {
        return Err(DbError::NewerSchema {
            found: version,
            supported: SCHEMA_VERSION,
        });
    }
    if version < SCHEMA_VERSION {
        return Err(DbError::OlderSchema {
            found: version,
            expected: SCHEMA_VERSION,
        });
    }

    Ok(())
}

fn existing_version(conn: &Connection) -> Result<Option<i64>, DbError> {
    let table_exists: i64 = conn.query_row(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = '_schema_meta'",
        [],
        |row| row.get(0),
    )?;
    if table_exists == 0 {
        return Ok(None);
    }
    let row_count: i64 = conn.query_row(
        "SELECT COUNT(*) FROM _schema_meta WHERE id = 1",
        [],
        |row| row.get(0),
    )?;
    if row_count == 0 {
        return Ok(None);
    }
    let version: i64 = conn.query_row(
        "SELECT schema_version FROM _schema_meta WHERE id = 1",
        [],
        |row| row.get(0),
    )?;
    Ok(Some(version))
}

fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_db(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "agent-core-test-{}-{}-{name}",
            std::process::id(),
            unix_now()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir.join("agent.db")
    }

    #[test]
    fn first_run_creates_all_tables_and_pragmas() {
        let path = temp_db("first");
        let conn = open(&path).unwrap();

        let journal_mode: String = conn
            .query_row("PRAGMA journal_mode", [], |r| r.get(0))
            .unwrap();
        assert_eq!(journal_mode.to_lowercase(), "wal");

        let foreign_keys: i64 = conn
            .query_row("PRAGMA foreign_keys", [], |r| r.get(0))
            .unwrap();
        assert_eq!(foreign_keys, 1);

        let version: i64 = conn
            .query_row(
                "SELECT schema_version FROM _schema_meta WHERE id = 1",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(version, SCHEMA_VERSION);

        let mut stmt = conn
            .prepare("SELECT name FROM sqlite_master WHERE type = 'table'")
            .unwrap();
        let names: Vec<String> = stmt
            .query_map([], |r| r.get(0))
            .unwrap()
            .map(|r| r.unwrap())
            .collect();

        for expected in [
            "_schema_meta",
            "sessions",
            "action_trace",
            "trace_payloads",
            "code_entities",
            "code_entities_fts",
            "entity_edges",
            "entity_embeddings",
            "read_cache",
            "schema_tables",
            "schema_columns",
            "schema_constraints",
            "schema_migrations",
            "test_baselines",
            "flaky_registry",
            "tig_snapshots",
            "tig_verdicts",
            "user_overrides",
            "constraints",
            "protected_work",
            "git_convention_cache",
            "process_registry",
            "package_audits",
            "project_memory",
            "project_memory_fts",
            "feasibility_checks",
            "task_plans",
            "compaction_gists",
        ] {
            assert!(
                names.iter().any(|n| n == expected),
                "missing table {expected}"
            );
        }

        drop(stmt);
        drop(conn);
        fs::remove_dir_all(path.parent().unwrap()).ok();
    }

    #[test]
    fn reopen_is_idempotent() {
        let path = temp_db("reopen");
        {
            let _conn = open(&path).unwrap();
        }
        let conn = open(&path).unwrap();
        let count: i64 = conn
            .query_row("SELECT COUNT(*) FROM _schema_meta", [], |r| r.get(0))
            .unwrap();
        assert_eq!(count, 1);
        drop(conn);
        fs::remove_dir_all(path.parent().unwrap()).ok();
    }

    #[test]
    fn rejects_newer_schema() {
        let path = temp_db("newer");
        {
            let conn = open(&path).unwrap();
            conn.execute(
                "UPDATE _schema_meta SET schema_version = 999 WHERE id = 1",
                [],
            )
            .unwrap();
        }
        match open(&path) {
            Err(DbError::NewerSchema { found: 999, .. }) => {}
            other => panic!("expected NewerSchema, got {other:?}"),
        }
        fs::remove_dir_all(path.parent().unwrap()).ok();
    }
}
