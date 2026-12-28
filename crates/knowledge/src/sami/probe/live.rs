//! Live SQLite schema reading (split from probe.rs for the
//! ≤400-line rule): tables, columns, foreign keys, row counts.

use std::collections::HashMap;
use std::path::Path;

#[derive(Debug)]
pub(super) struct LiveColumn {
    pub(super) name: String,
    pub(super) decl_type: String,
    pub(super) not_null: bool,
    pub(super) pk_rank: i64,
}

#[derive(Debug)]
pub(super) struct LiveFk {
    pub(super) from_cols: Vec<String>,
    pub(super) ref_table: String,
    pub(super) ref_cols: Vec<Option<String>>,
}

#[derive(Debug)]
pub(super) struct LiveTable {
    pub(super) columns: Vec<LiveColumn>,
    pub(super) fks: Vec<LiveFk>,
    pub(super) row_count: Option<i64>,
}

type FkAccum = (Vec<String>, Vec<Option<String>>, String);

fn quote_ident(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

pub(super) fn read_live(path: &Path) -> Result<HashMap<String, LiveTable>, rusqlite::Error> {
    let conn =
        rusqlite::Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let mut names: Vec<String> = Vec::new();
    {
        let mut stmt = conn.prepare(
            "SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%'",
        )?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        for row in rows {
            names.push(row?);
        }
    }
    let mut out: HashMap<String, LiveTable> = HashMap::new();
    for name in names {
        let mut columns: Vec<LiveColumn> = Vec::new();
        {
            let sql = format!("PRAGMA table_info({})", quote_ident(&name));
            let mut stmt = conn.prepare(&sql)?;
            let rows = stmt.query_map([], |r| {
                Ok((
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, i64>(3)?,
                    r.get::<_, i64>(5)?,
                ))
            })?;
            for row in rows {
                let (col_name, decl_type, notnull, pk) = row?;
                columns.push(LiveColumn {
                    name: col_name,
                    decl_type,
                    not_null: notnull != 0,
                    pk_rank: pk,
                });
            }
        }
        let mut fk_groups: HashMap<i64, FkAccum> = HashMap::new();
        {
            let sql = format!("PRAGMA foreign_key_list({})", quote_ident(&name));
            let mut stmt = conn.prepare(&sql)?;
            let rows = stmt.query_map([], |r| {
                Ok((
                    r.get::<_, i64>(0)?,            // id
                    r.get::<_, String>(2)?,         // ref table
                    r.get::<_, String>(3)?,         // from col
                    r.get::<_, Option<String>>(4)?, // to col (NULL = implicit PK)
                ))
            })?;
            let mut ordered: Vec<(i64, String, String, Option<String>)> = Vec::new();
            for row in rows {
                ordered.push(row?);
            }
            for (id, ref_table, from, to) in ordered {
                let entry = fk_groups
                    .entry(id)
                    .or_insert_with(|| (Vec::new(), Vec::new(), ref_table.clone()));
                entry.0.push(from);
                entry.1.push(to);
            }
        }
        let fks: Vec<LiveFk> = fk_groups
            .into_values()
            .map(|(from_cols, ref_cols, ref_table)| LiveFk {
                from_cols,
                ref_table,
                ref_cols,
            })
            .collect();
        let row_count = conn
            .query_row(
                &format!("SELECT COUNT(*) FROM {}", quote_ident(&name)),
                [],
                |r| r.get::<_, i64>(0),
            )
            .ok();
        out.insert(
            name,
            LiveTable {
                columns,
                fks,
                row_count,
            },
        );
    }
    Ok(out)
}
