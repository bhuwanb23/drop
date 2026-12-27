//! Knowledge graph queries over the resolved edge graph (sub-phase 1.3).
//!
//! Both queries key on qualified names (not entity UUIDs) so they keep
//! working for external (NULL-target) edges and across incremental
//! re-indexes that replace entity UUIDs.

use rusqlite::{params, Connection};

/// One caller of an entity: who calls it, and where.
#[derive(Debug, Clone, PartialEq)]
pub struct CallerInfo {
    pub qualified_name: String,
    pub file_path: String,
    pub line_start: i64,
    pub edge_type: String,
    pub weight: f64,
}

/// One outgoing dependency of an entity.
#[derive(Debug, Clone, PartialEq)]
pub struct DependencyInfo {
    /// Qualified name of the target (raw name for external targets).
    pub to_qualified_name: String,
    /// File of the target entity; `None` for external (NULL) targets.
    pub file_path: Option<String>,
    pub edge_type: String,
    pub weight: f64,
    /// True when the target resolved to a local entity.
    pub resolved: bool,
}

/// All `Calls` edges pointing at `qualified_name`, strongest first.
pub fn get_callers(
    conn: &Connection,
    qualified_name: &str,
) -> Result<Vec<CallerInfo>, rusqlite::Error> {
    let mut stmt = conn.prepare(
        "SELECT e.from_qualified_name, c.file_path, c.line_start, e.edge_type, e.weight \
         FROM entity_edges e \
         JOIN code_entities c ON c.entity_id = e.from_entity_id \
         WHERE e.to_qualified_name = ?1 AND e.edge_type = 'Calls' \
         ORDER BY e.weight DESC, e.from_qualified_name",
    )?;
    let rows = stmt.query_map(params![qualified_name], |r| {
        Ok(CallerInfo {
            qualified_name: r.get(0)?,
            file_path: r.get(1)?,
            line_start: r.get(2)?,
            edge_type: r.get(3)?,
            weight: r.get(4)?,
        })
    })?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row?);
    }
    Ok(out)
}

/// All outgoing edges of `qualified_name` (any type), grouped with
/// external targets included (`resolved == false`, no file).
pub fn get_dependencies(
    conn: &Connection,
    qualified_name: &str,
) -> Result<Vec<DependencyInfo>, rusqlite::Error> {
    let mut stmt = conn.prepare(
        "SELECT e.to_qualified_name, t.file_path, e.edge_type, e.weight, \
                e.to_entity_id IS NOT NULL \
         FROM entity_edges e \
         LEFT JOIN code_entities t ON t.entity_id = e.to_entity_id \
         WHERE e.from_qualified_name = ?1 \
         ORDER BY e.edge_type, e.weight DESC, e.to_qualified_name",
    )?;
    let rows = stmt.query_map(params![qualified_name], |r| {
        Ok(DependencyInfo {
            to_qualified_name: r.get(0)?,
            file_path: r.get(1)?,
            edge_type: r.get(2)?,
            weight: r.get(3)?,
            resolved: r.get(4)?,
        })
    })?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row?);
    }
    Ok(out)
}
