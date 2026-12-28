//! SAMI base (sub-phase 1.10): the schema graph data layer —
//! migration discovery, SQL DDL parsing, topological schema
//! composition, lock-risk classification, stable-ID persistence,
//! a SQLite-only live prober, ORM-model linking, and the query
//! interface Phase 11's safety checks will consume. The SAMI
//! reasoning layer (5-check gate, FK-impact traversal) is Phase 11.

mod compose;
mod discover;
mod frameworks;
mod frameworks_more;
mod lockrisk;
mod orm;
mod parse;
mod probe;
mod queries;
mod write;

pub use lockrisk::LockRisk;
pub use orm::link_orm_models;
pub use probe::{probe_and_reconcile, ProbeOutcome};
pub use queries::{
    all_tables, columns_of, foreign_keys_referencing, migration_order, migrations_touching,
    ColumnRow, FkRow, MigrationRow, TableRow,
};

pub use compose::{
    compose_all, topo_order, ComposeReport, ConstraintKind, MutableColumn, MutableConstraint,
    MutableIndex, MutableSchema, MutableTable, TableKey, TopoOutcome,
};
pub use discover::discover;
pub use parse::{detect_dialect, parse_file, parse_sql_text, ParsedFile};

use std::fmt;
use std::path::PathBuf;

/// Migration framework a discovered file belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Framework {
    Django,
    Alembic,
    Flyway,
    Liquibase,
    Rails,
    Prisma,
    TypeOrm,
    Diesel,
    RawSql,
}

impl fmt::Display for Framework {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = match self {
            Self::Django => "Django",
            Self::Alembic => "Alembic",
            Self::Flyway => "Flyway",
            Self::Liquibase => "Liquibase",
            Self::Rails => "Rails ActiveRecord",
            Self::Prisma => "Prisma",
            Self::TypeOrm => "TypeORM",
            Self::Diesel => "Diesel",
            Self::RawSql => "raw SQL",
        };
        write!(f, "{name}")
    }
}

/// Target database dialect for parsing/lock rules. Stored in
/// `_schema_meta.database_dialect`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DbDialect {
    PostgreSql,
    MySql,
    Sqlite,
    MsSql,
    Generic,
}

impl DbDialect {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::PostgreSql => "postgresql",
            Self::MySql => "mysql",
            Self::Sqlite => "sqlite",
            Self::MsSql => "sqlserver",
            Self::Generic => "generic",
        }
    }

    /// Lock-risk ruleset key (MySQL/MariaDB share one).
    pub fn lock_family(&self) -> &'static str {
        match self {
            Self::MySql => "mysql",
            Self::Sqlite => "sqlite",
            _ => "postgresql",
        }
    }
}

/// One discovered migration file (pre-composition inventory row).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MigrationFileRecord {
    /// Absolute path of the migration file.
    pub file_path: PathBuf,
    /// Path relative to the project root (`/`-separated).
    pub relative_path: String,
    pub framework: Framework,
    /// Version/timestamp/revision extracted from the filename or
    /// file content (e.g. `0001_initial`, `a1b2c3d4e5f6`).
    pub version_string: String,
    /// Comparable integer ordering (timestamps, sequences, Flyway
    /// semantic packing; Alembic hashes fall back to mtime secs).
    pub version_order: i64,
    pub is_up: bool,
    pub is_down: bool,
    /// SHA-256 hex of file bytes (indexer parity).
    pub checksum: String,
    /// Version strings that must apply before this migration
    /// (Alembic down_revision, Django dependencies, Flyway sequence).
    pub predecessors: Vec<String>,
    /// File mtime (unix secs) — Alembic ordering tiebreaker.
    pub modified_secs: i64,
}

/// Outcome counts of one `build_schema_graph` run (coordinator
/// step + CLI status consume these).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SchemaStats {
    pub dialect: Option<DbDialect>,
    pub frameworks: Vec<Framework>,
    pub tables: usize,
    pub columns: usize,
    pub constraints: usize,
    pub primary_keys: usize,
    pub foreign_keys: usize,
    pub uniques: usize,
    pub indexes: usize,
    /// All discovered migration records (up + down).
    pub migrations: usize,
    /// Up migrations actually composed.
    pub applied_migrations: usize,
    pub orphans: usize,
    pub cycle_detected: bool,
    pub parse_errors: usize,
    /// Live SQLite probe ran and reconciled.
    pub probed: bool,
    pub drift_tables: usize,
    pub orm_models: usize,
}

fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

/// Full SAMI-base build: discover → detect dialect → compose in
/// topological order → persist. Caller owns transactions beyond
/// the internal ones; errors surface as rusqlite errors (the
/// coordinator step degrades gracefully).
pub fn build_schema_graph(
    root: &std::path::Path,
    conn: &rusqlite::Connection,
    git_commit: &str,
) -> Result<SchemaStats, rusqlite::Error> {
    let records = discover(root);
    let dialect = detect_dialect(root, &records);
    conn.execute(
        "UPDATE _schema_meta SET database_dialect = ?1 WHERE id = 1",
        rusqlite::params![dialect.as_str()],
    )?;
    let (schema, report) = compose::compose_all(&records, dialect);
    let parsed: std::collections::HashMap<usize, ParsedFile> = report
        .parsed
        .iter()
        .map(|(i, p)| (*i, clone_parsed(p)))
        .collect();
    write::write_schema_graph(
        conn,
        &schema,
        &records,
        &parsed,
        dialect,
        now_secs(),
        git_commit,
    )?;

    let created_tables: Vec<(String, Vec<compose::TableKey>)> = report
        .parsed
        .iter()
        .map(|(idx, parsed_file)| {
            let keys: Vec<compose::TableKey> = parsed_file
                .statements
                .iter()
                .filter_map(|s| match s {
                    sqlparser::ast::Statement::CreateTable(ct) => {
                        Some(compose::object_key(&ct.name))
                    }
                    _ => None,
                })
                .collect();
            (records[*idx].relative_path.clone(), keys)
        })
        .filter(|(_, keys)| !keys.is_empty())
        .collect();
    let outcome = probe::probe_and_reconcile(conn, root, &schema, &created_tables, now_secs());
    let orm_models = orm::link_orm_models(root, conn, git_commit)?;

    let mut frameworks: Vec<Framework> = Vec::new();
    for record in &records {
        if !frameworks.contains(&record.framework) {
            frameworks.push(record.framework);
        }
    }
    let kind_count = |kind: ConstraintKind| -> usize {
        schema
            .tables
            .values()
            .flat_map(|t| t.constraints.iter())
            .filter(|c| c.kind == kind)
            .count()
    };
    Ok(SchemaStats {
        dialect: Some(dialect),
        frameworks,
        tables: schema.tables.len(),
        columns: schema.tables.values().map(|t| t.columns.len()).sum(),
        constraints: schema.tables.values().map(|t| t.constraints.len()).sum(),
        primary_keys: kind_count(ConstraintKind::Pk),
        foreign_keys: kind_count(ConstraintKind::Fk),
        uniques: kind_count(ConstraintKind::Unique),
        indexes: schema.indexes.len(),
        migrations: records.len(),
        applied_migrations: report.applied.len(),
        orphans: report.orphans.len(),
        cycle_detected: !report.cycle.is_empty(),
        parse_errors: report.parse_errors,
        probed: outcome.probed,
        drift_tables: outcome.drift_tables,
        orm_models,
    })
}

fn clone_parsed(p: &ParsedFile) -> ParsedFile {
    ParsedFile {
        statements: p.statements.clone(),
        parse_errors: p.parse_errors,
    }
}
