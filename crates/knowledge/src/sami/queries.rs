//! Schema graph query interface (sub-phase 1.10): the five guide
//! queries Phase 11's SAMI safety checks consume. FK-referencing
//! lookup is index-backed (`idx_schema_constraints_ref`) and
//! targets <1ms at realistic schema sizes.

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableRow {
    pub table_id: String,
    pub name: String,
    pub schema_name: String,
    pub row_count_estimate: i64,
    pub has_data: bool,
    pub has_drift: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ColumnRow {
    pub column_id: String,
    pub name: String,
    pub data_type: String,
    pub nullable: bool,
    pub default_value: Option<String>,
    pub position: i64,
    pub is_primary_key: bool,
    pub data_type_category: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FkRow {
    pub constraint_id: String,
    pub name: String,
    /// JSON array of source `column_id`s.
    pub column_ids: String,
    pub cascade_delete: Option<String>,
    pub cascade_update: Option<String>,
    pub from_table_name: String,
    pub ref_table_name: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MigrationRow {
    pub migration_id: String,
    pub file_path: String,
    pub version_string: String,
    pub version_order: i64,
    pub applied_at: Option<i64>,
    pub reversible: bool,
    pub lock_risk: Option<String>,
}

/// Query 1: all tables in the composed schema.
pub fn all_tables(conn: &rusqlite::Connection) -> Result<Vec<TableRow>, rusqlite::Error> {
    let mut stmt = conn.prepare(
        "SELECT table_id, name, schema_name, row_count_estimate, has_data, has_drift
         FROM schema_tables
         WHERE git_commit = (SELECT MAX(git_commit) FROM schema_tables)
         ORDER BY schema_name, name",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(TableRow {
            table_id: r.get(0)?,
            name: r.get(1)?,
            schema_name: r.get(2)?,
            row_count_estimate: r.get::<_, Option<i64>>(3)?.unwrap_or(0),
            has_data: r.get::<_, i64>(4)? != 0,
            has_drift: r.get::<_, i64>(5)? != 0,
        })
    })?;
    rows.collect()
}

/// Query 2: all columns of a table, in position order.
pub fn columns_of(
    conn: &rusqlite::Connection,
    table_id: &str,
) -> Result<Vec<ColumnRow>, rusqlite::Error> {
    let mut stmt = conn.prepare(
        "SELECT column_id, name, data_type, nullable, default_value, position,
                is_primary_key, data_type_category
         FROM schema_columns WHERE table_id = ?1 ORDER BY position",
    )?;
    let rows = stmt.query_map([table_id], |r| {
        Ok(ColumnRow {
            column_id: r.get(0)?,
            name: r.get(1)?,
            data_type: r.get(2)?,
            nullable: r.get::<_, i64>(3)? != 0,
            default_value: r.get(4)?,
            position: r.get(5)?,
            is_primary_key: r.get::<_, i64>(6)? != 0,
            data_type_category: r.get(7)?,
        })
    })?;
    rows.collect()
}

/// Query 3 (the BFS query): every FK constraint referencing a
/// table — "what breaks if I drop/modify this table?"
pub fn foreign_keys_referencing(
    conn: &rusqlite::Connection,
    ref_table_id: &str,
) -> Result<Vec<FkRow>, rusqlite::Error> {
    let mut stmt = conn.prepare(
        "SELECT sc.constraint_id, sc.name, sc.column_ids, sc.cascade_delete,
                sc.cascade_update, st_from.name, st_ref.name
         FROM schema_constraints sc
         JOIN schema_tables st_from ON st_from.table_id = sc.table_id
         JOIN schema_tables st_ref ON st_ref.table_id = sc.ref_table_id
         WHERE sc.ref_table_id = ?1 AND sc.constraint_type = 'FK'",
    )?;
    let rows = stmt.query_map([ref_table_id], |r| {
        Ok(FkRow {
            constraint_id: r.get(0)?,
            name: r.get(1)?,
            column_ids: r.get(2)?,
            cascade_delete: r.get(3)?,
            cascade_update: r.get(4)?,
            from_table_name: r.get(5)?,
            ref_table_name: r.get(6)?,
        })
    })?;
    rows.collect()
}

/// Query 4: migration application order.
pub fn migration_order(conn: &rusqlite::Connection) -> Result<Vec<MigrationRow>, rusqlite::Error> {
    let mut stmt = conn.prepare(
        "SELECT migration_id, file_path, version_string, version_order, applied_at,
                reversible, lock_risk
         FROM schema_migrations ORDER BY version_order ASC",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(MigrationRow {
            migration_id: r.get(0)?,
            file_path: r.get(1)?,
            version_string: r.get(2)?,
            version_order: r.get(3)?,
            applied_at: r.get(4)?,
            reversible: r.get::<_, i64>(5)? != 0,
            lock_risk: r.get(6)?,
        })
    })?;
    rows.collect()
}

/// Query 5: migrations whose operations touch a table (substring
/// match over operations JSON — acceptable below ~1,000 files).
pub fn migrations_touching(
    conn: &rusqlite::Connection,
    table_name: &str,
) -> Result<Vec<MigrationRow>, rusqlite::Error> {
    let mut stmt = conn.prepare(
        "SELECT migration_id, file_path, version_string, version_order, applied_at,
                reversible, lock_risk
         FROM schema_migrations
         WHERE operations LIKE '%' || ?1 || '%'
         ORDER BY version_order ASC",
    )?;
    let rows = stmt.query_map([table_name], |r| {
        Ok(MigrationRow {
            migration_id: r.get(0)?,
            file_path: r.get(1)?,
            version_string: r.get(2)?,
            version_order: r.get(3)?,
            applied_at: r.get(4)?,
            reversible: r.get::<_, i64>(5)? != 0,
            lock_risk: r.get(6)?,
        })
    })?;
    rows.collect()
}
