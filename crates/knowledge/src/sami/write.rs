//! Schema graph persistence (sub-phase 1.10): stable UUIDv5 IDs
//! (same names → same IDs across runs, so FK references stay
//! valid), data-type categorisation, and a single-transaction
//! rebuild of `schema_tables`/`schema_columns`/
//! `schema_constraints`/`schema_migrations` from the composed
//! state. Full-replace semantics: the tables are derived state.

use super::compose::{ConstraintKind, MutableConstraint, MutableSchema, TableKey};
use super::lockrisk::file_risk;
use super::parse::{summarize, ParsedFile};
use super::{DbDialect, Framework, MigrationFileRecord};
use std::collections::HashMap;
use uuid::Uuid;

/// Fixed namespace for schema-entity UUIDv5 derivation.
const NAMESPACE: Uuid = Uuid::from_u128(0x6ba7_b810_9dad_11d1_80b4_00c0_4fd4_30c8);

fn v5(name: &str) -> String {
    Uuid::new_v5(&NAMESPACE, name.as_bytes()).to_string()
}

pub fn table_id(key: &TableKey) -> String {
    v5(&format!("{}.{}", key.0, key.1))
}

pub fn column_id(table_id: &str, column: &str) -> String {
    v5(&format!("{table_id}.{column}"))
}

fn constraint_id(table_name: &str, c: &MutableConstraint) -> String {
    match &c.name {
        Some(name) => v5(&format!("{table_name}.{name}")),
        None => v5(&format!(
            "{table_name}.{}.{}",
            c.kind.as_str(),
            c.columns.join(",")
        )),
    }
}

/// Broad type category for SAMI compatibility reasoning (guide
/// mapping). Arrays (`T[]`) categorise as ARRAY before base type.
pub fn data_type_category(data_type: &str) -> &'static str {
    let upper = data_type.to_uppercase();
    let trimmed = upper.trim();
    if trimmed.ends_with("[]") || trimmed.starts_with("ARRAY") {
        return "ARRAY";
    }
    let base = trimmed
        .split(['(', ' ', '[', ')'])
        .next()
        .unwrap_or("")
        .trim();
    match base {
        "VARCHAR" | "CHAR" | "TEXT" | "CHARACTER" | "CLOB" | "NVARCHAR" | "NCHAR" | "BPCHAR" => {
            "TEXT"
        }
        "INTEGER" | "INT" | "BIGINT" | "SMALLINT" | "DECIMAL" | "NUMERIC" | "FLOAT" | "DOUBLE"
        | "REAL" | "MONEY" | "TINYINT" | "MEDIUMINT" | "INT2" | "INT4" | "INT8" | "SERIAL"
        | "BIGSERIAL" => "NUMERIC",
        "DATE" | "TIME" | "TIMESTAMP" | "TIMESTAMPTZ" | "INTERVAL" | "DATETIME" | "DATETIME2" => {
            "TEMPORAL"
        }
        "BLOB" | "BYTEA" | "VARBINARY" | "BINARY" | "IMAGE" | "BYTES" => "BINARY",
        "BOOLEAN" | "BOOL" | "BIT" => "BOOLEAN",
        "JSON" | "JSONB" => "JSON",
        "ENUM" => "ENUM",
        "UUID" => "UUID",
        "POINT" | "LINE" | "POLYGON" | "GEOMETRY" | "GEOGRAPHY" => "GEOMETRIC",
        _ => {
            if trimmed.contains("JSON") {
                "JSON"
            } else {
                "OTHER"
            }
        }
    }
}

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            _ => out.push(c),
        }
    }
    out
}

fn json_string_array(items: &[String]) -> String {
    let parts: Vec<String> = items
        .iter()
        .map(|i| format!("\"{}\"", json_escape(i)))
        .collect();
    format!("[{}]", parts.join(","))
}

/// Reversibility heuristic: down migrations are themselves
/// irreversible rows; Diesel ups pair with a down file; Alembic
/// ups need a non-`pass`-only `downgrade()`; everything else true.
fn is_reversible(record: &MigrationFileRecord, records: &[MigrationFileRecord]) -> bool {
    if record.is_down {
        return false;
    }
    match record.framework {
        Framework::Diesel => records
            .iter()
            .any(|r| r.is_down && r.version_string == record.version_string),
        Framework::Alembic => {
            let body = std::fs::read(&record.file_path).map_or_else(
                |_| String::new(),
                |b| String::from_utf8_lossy(&b).into_owned(),
            );
            // pass-only downgrades don't count as reversible.
            body.find("def downgrade").is_some_and(|pos| {
                body[pos..]
                    .lines()
                    .skip(1)
                    .find(|l| !l.trim().is_empty())
                    .is_none_or(|l| l.trim() != "pass")
            })
        }
        _ => true,
    }
}

/// Rebuild all four schema tables from the composed state in one
/// transaction. `parsed` maps record index → parsed statements
/// (lock risk + operations summaries); missing entries (down
/// records) yield LOW risk and empty operations.
pub fn write_schema_graph(
    conn: &rusqlite::Connection,
    schema: &MutableSchema,
    records: &[MigrationFileRecord],
    parsed: &HashMap<usize, ParsedFile>,
    dialect: DbDialect,
    indexed_at: i64,
    git_commit: &str,
) -> Result<(), rusqlite::Error> {
    let tx = conn.unchecked_transaction()?;
    tx.execute_batch(
        "DELETE FROM schema_constraints;
         DELETE FROM schema_columns;
         DELETE FROM schema_tables;
         DELETE FROM schema_migrations;",
    )?;

    let mut table_keys: Vec<&TableKey> = schema.tables.keys().collect();
    table_keys.sort();
    let mut table_ids: HashMap<&TableKey, String> = HashMap::new();
    let mut column_ids: HashMap<(&TableKey, String), String> = HashMap::new();
    {
        let mut stmt = tx.prepare(
            "INSERT INTO schema_tables (table_id, name, schema_name, row_count_estimate,
                 has_data, indexed_at, git_commit, has_drift)
             VALUES (?1, ?2, ?3, 0, ?4, ?5, ?6, 0)",
        )?;
        for key in &table_keys {
            let table = &schema.tables[*key];
            let id = table_id(key);
            stmt.execute(rusqlite::params![
                id,
                table.name,
                table.schema_name,
                i64::from(table.has_data),
                indexed_at,
                git_commit,
            ])?;
            table_ids.insert(key, id);
        }
    }
    {
        let mut stmt = tx.prepare(
            "INSERT INTO schema_columns (column_id, table_id, name, data_type, nullable,
                 default_value, position, is_primary_key, data_type_category, is_definition)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 1)",
        )?;
        for key in &table_keys {
            let table = &schema.tables[*key];
            let tid = &table_ids[*key];
            for (idx, col) in table.columns.iter().enumerate() {
                let cid = column_id(tid, &col.name);
                column_ids.insert((*key, col.name.clone()), cid.clone());
                stmt.execute(rusqlite::params![
                    cid,
                    tid,
                    col.name,
                    col.data_type,
                    i64::from(col.nullable),
                    col.default_value,
                    (idx + 1) as i64,
                    i64::from(col.is_primary_key),
                    data_type_category(&col.data_type),
                ])?;
            }
        }
    }
    {
        let mut stmt = tx.prepare(
            "INSERT INTO schema_constraints (constraint_id, table_id, name, constraint_type,
                 column_ids, ref_table_id, ref_column_ids, cascade_delete, cascade_update,
                 is_deferrable)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        )?;
        for key in &table_keys {
            let table = &schema.tables[*key];
            let tid = &table_ids[*key];
            for c in &table.constraints {
                let display_name = c.name.clone().unwrap_or_else(|| {
                    format!(
                        "{}_{}_{}",
                        table.name,
                        c.kind.as_str().to_lowercase(),
                        c.columns.join("_")
                    )
                });
                let own_ids: Vec<String> = c
                    .columns
                    .iter()
                    .filter_map(|col| column_ids.get(&(*key, col.clone())))
                    .cloned()
                    .collect();
                let (ref_tid, ref_cids): (Option<String>, Option<String>) =
                    match (&c.kind, &c.ref_table) {
                        (ConstraintKind::Fk, Some(ref_key)) => {
                            let rt = table_ids.get(ref_key).cloned();
                            let refs: Vec<String> = match &c.ref_columns {
                                Some(cols) if !cols.is_empty() => cols
                                    .iter()
                                    .filter_map(|col| column_ids.get(&(ref_key, col.clone())))
                                    .cloned()
                                    .collect(),
                                // Implicit reference → target PK columns.
                                _ => match schema.table(ref_key) {
                                    Some(ref_table) => ref_table
                                        .columns
                                        .iter()
                                        .filter(|col| col.is_primary_key)
                                        .filter_map(|col| {
                                            column_ids.get(&(ref_key, col.name.clone()))
                                        })
                                        .cloned()
                                        .collect(),
                                    None => Vec::new(),
                                },
                            };
                            if rt.is_none() {
                                log::warn!(
                                    "sami: FK {} references unknown table {}.{} — ref ids NULL",
                                    display_name,
                                    ref_key.0,
                                    ref_key.1
                                );
                            }
                            let ref_json = if refs.is_empty() {
                                None
                            } else {
                                Some(json_string_array(&refs))
                            };
                            (rt, ref_json)
                        }
                        _ => (None, None),
                    };
                stmt.execute(rusqlite::params![
                    constraint_id(&table.name, c),
                    tid,
                    display_name,
                    c.kind.as_str(),
                    json_string_array(&own_ids),
                    ref_tid,
                    ref_cids,
                    c.cascade_delete,
                    c.cascade_update,
                    i64::from(c.is_deferrable),
                ])?;
            }
        }
    }
    {
        let mut stmt = tx.prepare(
            "INSERT INTO schema_migrations (migration_id, file_path, version_string,
                 version_order, checksum, applied_at, reversible, lock_risk, operations,
                 git_commit)
             VALUES (?1, ?2, ?3, ?4, ?5, NULL, ?6, ?7, ?8, ?9)",
        )?;
        for (idx, record) in records.iter().enumerate() {
            let empty = ParsedFile::default();
            let parsed_file = parsed.get(&idx).unwrap_or(&empty);
            let risk = if record.is_down {
                "LOW"
            } else {
                file_risk(&parsed_file.statements, dialect).as_str()
            };
            let summaries: Vec<String> = parsed_file.statements.iter().map(summarize).collect();
            stmt.execute(rusqlite::params![
                v5(&record.relative_path),
                record.relative_path,
                record.version_string,
                record.version_order,
                record.checksum,
                i64::from(is_reversible(record, records)),
                risk,
                json_string_array(&summaries),
                git_commit,
            ])?;
        }
    }
    tx.commit()
}
