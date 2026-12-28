//! Live schema prober (sub-phase 1.10, SQLite only): reconciles
//! the migration-derived schema against a live SQLite database
//! located via `DATABASE_URL` (`.env` files first, then the
//! environment variable). PostgreSQL/MySQL URLs are skipped
//! diagnostically in 1.10 — their drivers are deferred.
//!
//! Reconciliation flags `has_drift` on composed tables whose live
//! counterpart differs (missing table/column, type/nullability
//! mismatch, FK mismatch), fills `row_count_estimate` via
//! `COUNT(*)`, and stamps `applied_at` heuristically: a migration
//! counts as applied when every table it creates exists live with
//! no drift. Live-only tables/columns log warnings (schema
//! drift) — they have no composed row to flag.

use super::compose::{MutableSchema, TableKey};
use super::write::table_id;
use std::collections::HashSet;

mod live;

use live::{read_live, LiveColumn};
use std::path::{Path, PathBuf};

#[derive(Debug, Default, Clone)]
pub struct ProbeOutcome {
    pub probed: bool,
    pub skipped_reason: Option<String>,
    pub drift_tables: usize,
    pub applied_migrations: usize,
}

impl ProbeOutcome {
    fn skipped(reason: &str) -> Self {
        log::debug!("sami probe skipped: {reason}");
        Self {
            probed: false,
            skipped_reason: Some(reason.to_string()),
            drift_tables: 0,
            applied_migrations: 0,
        }
    }
}

fn read_lossy(path: &Path) -> String {
    std::fs::read(path).map_or_else(
        |_| String::new(),
        |b| String::from_utf8_lossy(&b).into_owned(),
    )
}

fn env_url(root: &Path) -> Option<String> {
    for name in [".env", ".env.local", ".env.development", ".env.test"] {
        let body = read_lossy(&root.join(name));
        for line in body.lines() {
            let trimmed = line.trim();
            if let Some(rest) = trimmed.strip_prefix("DATABASE_URL") {
                if let Some(value) = rest.trim_start().strip_prefix('=') {
                    let value = value.trim().trim_matches(['"', '\'', ';']);
                    if !value.is_empty() {
                        return Some(value.to_string());
                    }
                }
            }
        }
    }
    std::env::var("DATABASE_URL")
        .ok()
        .filter(|v| !v.trim().is_empty())
}

/// `sqlite:///abs/path.db`, `sqlite://rel.db`, `file:path.db?mode=ro`
/// → path. Other schemes (postgres://, mysql://…) → None.
fn sqlite_path_from_url(url: &str) -> Option<PathBuf> {
    let trimmed = url.trim();
    let mut rest = trimmed;
    for prefix in ["sqlite://", "sqlite:", "file:"] {
        if let Some(stripped) = rest.strip_prefix(prefix) {
            rest = stripped;
            break;
        }
    }
    if rest == trimmed && trimmed.contains("://") {
        return None; // foreign scheme — probe skipped in 1.10
    }
    let mut path = rest.split('?').next().unwrap_or(rest);
    // Collapse leading slashes, preserving a Unix absolute path and
    // stripping the slash before a Windows drive letter.
    loop {
        if let Some(after) = path.strip_prefix("//") {
            path = after;
            continue;
        }
        if path.starts_with('/') && path.len() > 2 && path.as_bytes().get(2) == Some(&b':') {
            path = &path[1..];
        }
        break;
    }
    if path.is_empty() {
        None
    } else {
        Some(PathBuf::from(path))
    }
}

fn fk_key(from_cols: &[String], ref_table: &str, ref_cols: &[String]) -> String {
    format!(
        "{}->{ref_table}({})",
        from_cols.join(","),
        ref_cols.join(",")
    )
}

/// Probe the live SQLite DB (if locatable) and reconcile. Never
/// errors: every failure path degrades to a skipped/no-op outcome
/// with a diagnostic or warning log.
pub fn probe_and_reconcile(
    analysis: &rusqlite::Connection,
    root: &Path,
    schema: &MutableSchema,
    created_tables: &[(String, Vec<TableKey>)],
    now: i64,
) -> ProbeOutcome {
    let Some(db_path) = env_url(root).and_then(|u| sqlite_path_from_url(&u)) else {
        return ProbeOutcome::skipped("no sqlite DATABASE_URL found");
    };
    if !db_path.is_file() {
        return ProbeOutcome::skipped(&format!("database file not found: {}", db_path.display()));
    }
    let live = match read_live(&db_path) {
        Ok(l) => l,
        Err(e) => {
            log::warn!("sami: live probe failed ({e}) — migration-derived schema used as-is");
            return ProbeOutcome::skipped(&format!("connection failed: {e}"));
        }
    };

    let mut drift: HashSet<TableKey> = HashSet::new();
    for (key, table) in &schema.tables {
        let Some(live_table) = live.get(&table.name) else {
            log::warn!(
                "sami: table {}.{} in migrations but not in live DB (not applied yet?)",
                key.0,
                key.1
            );
            drift.insert(key.clone());
            continue;
        };
        for col in &table.columns {
            match live_table.columns.iter().find(|lc| lc.name == col.name) {
                None => {
                    log::warn!(
                        "sami: column {}.{} missing in live DB",
                        table.name,
                        col.name
                    );
                    drift.insert(key.clone());
                }
                Some(lc) => {
                    let type_mismatch = !lc.decl_type.trim().is_empty()
                        && lc.decl_type.trim().to_uppercase()
                            != col.data_type.trim().to_uppercase();
                    // PK columns skip nullability: SQLite reports
                    // INTEGER PRIMARY KEY as notnull=0 (rowid alias).
                    let null_mismatch = !col.is_primary_key && lc.not_null == col.nullable;
                    if type_mismatch || null_mismatch {
                        log::warn!(
                            "sami: column {}.{} differs live (type '{}' vs '{}', nullable {} vs {})",
                            table.name,
                            col.name,
                            lc.decl_type,
                            col.data_type,
                            !lc.not_null,
                            col.nullable
                        );
                        drift.insert(key.clone());
                    }
                }
            }
        }
        for lc in &live_table.columns {
            if !table.columns.iter().any(|c| c.name == lc.name) {
                log::warn!(
                    "sami: column {}.{} exists in live DB but not in migrations (drift)",
                    table.name,
                    lc.name
                );
                drift.insert(key.clone());
            }
        }
        // FK sets (implicit refs resolve to the target's PK cols).
        let composed_fks: HashSet<String> = table
            .constraints
            .iter()
            .filter(|c| c.kind.as_str() == "FK")
            .filter_map(|c| {
                let ref_key = c.ref_table.as_ref()?;
                let ref_cols = match &c.ref_columns {
                    Some(cols) if !cols.is_empty() => cols.clone(),
                    _ => schema
                        .table(ref_key)
                        .map(|rt| {
                            rt.columns
                                .iter()
                                .filter(|col| col.is_primary_key)
                                .map(|col| col.name.clone())
                                .collect()
                        })
                        .unwrap_or_default(),
                };
                Some(fk_key(&c.columns, &ref_key.1, &ref_cols))
            })
            .collect();
        let live_fks: HashSet<String> = live_table
            .fks
            .iter()
            .map(|fk| {
                let ref_pk: Vec<String> = live
                    .get(&fk.ref_table)
                    .map(|rt| {
                        let mut pks: Vec<&LiveColumn> =
                            rt.columns.iter().filter(|c| c.pk_rank > 0).collect();
                        pks.sort_by_key(|c| c.pk_rank);
                        pks.iter().map(|c| c.name.clone()).collect()
                    })
                    .unwrap_or_default();
                let resolved: Vec<String> = fk
                    .ref_cols
                    .iter()
                    .enumerate()
                    .map(|(i, c)| {
                        c.clone()
                            .or_else(|| ref_pk.get(i).cloned())
                            .unwrap_or_default()
                    })
                    .collect();
                fk_key(&fk.from_cols, &fk.ref_table, &resolved)
            })
            .collect();
        if composed_fks != live_fks {
            log::warn!(
                "sami: FK constraints on {} differ from live DB (drift)",
                table.name
            );
            drift.insert(key.clone());
        }
    }
    for name in live.keys() {
        if !schema.tables.values().any(|t| t.name == *name) {
            log::warn!("sami: table {name} exists in live DB but has no migration (schema drift)");
        }
    }

    let tx = match analysis.unchecked_transaction() {
        Ok(tx) => tx,
        Err(e) => {
            log::warn!("sami: reconcile transaction failed ({e})");
            return ProbeOutcome {
                probed: true,
                skipped_reason: None,
                drift_tables: drift.len(),
                applied_migrations: 0,
            };
        }
    };
    let mut update_err = false;
    for key in &drift {
        if let Err(e) = tx.execute(
            "UPDATE schema_tables SET has_drift = 1 WHERE table_id = ?1",
            [table_id(key)],
        ) {
            log::warn!("sami: has_drift update failed ({e})");
            update_err = true;
        }
    }
    for (key, table) in &schema.tables {
        if let Some(count) = live.get(&table.name).and_then(|lt| lt.row_count) {
            if let Err(e) = tx.execute(
                "UPDATE schema_tables SET row_count_estimate = ?1 WHERE table_id = ?2",
                rusqlite::params![count, table_id(key)],
            ) {
                log::warn!("sami: row estimate update failed ({e})");
                update_err = true;
            }
        }
    }
    let mut applied = 0usize;
    for (rel_path, created) in created_tables {
        let all_live = !created.is_empty()
            && created
                .iter()
                .all(|k| live.contains_key(&k.1) && !drift.contains(k));
        if all_live {
            match tx.execute(
                "UPDATE schema_migrations SET applied_at = ?1 WHERE file_path = ?2",
                rusqlite::params![now, rel_path],
            ) {
                Ok(_) => applied += 1,
                Err(e) => {
                    log::warn!("sami: applied_at update failed ({e})");
                    update_err = true;
                }
            }
        }
    }
    if let Err(e) = tx.commit() {
        log::warn!("sami: reconcile commit failed ({e})");
        update_err = true;
    }
    let _ = update_err;
    ProbeOutcome {
        probed: true,
        skipped_reason: None,
        drift_tables: drift.len(),
        applied_migrations: applied,
    }
}
