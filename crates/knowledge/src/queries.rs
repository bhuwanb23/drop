//! Knowledge graph queries over the resolved edge graph (sub-phase 1.3).
//!
//! Both queries key on qualified names (not entity UUIDs) so they keep
//! working for external (NULL-target) edges and across incremental
//! re-indexes that replace entity UUIDs.

use std::collections::HashSet;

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

/// Guide-shaped caller record for the 1.6 `get_callers` tool
/// (entity-id keyed, with name/signature for display).
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct CallerDetail {
    pub entity_id: String,
    pub name: String,
    pub qualified_name: String,
    pub file_path: String,
    pub line_start: i64,
    pub entity_type: String,
    pub signature: String,
}

/// Direct `Calls` callers of `target_entity_id`, ordered by location.
pub fn direct_callers(
    conn: &Connection,
    target_entity_id: &str,
) -> Result<Vec<CallerDetail>, rusqlite::Error> {
    let mut stmt = conn.prepare(
        "SELECT c.entity_id, c.name, c.qualified_name, c.file_path, c.line_start, \
                c.entity_type, c.signature \
         FROM entity_edges e \
         JOIN code_entities c ON c.entity_id = e.from_entity_id \
         WHERE e.to_entity_id = ?1 AND e.edge_type = 'Calls' \
         ORDER BY c.file_path, c.line_start",
    )?;
    let rows = stmt.query_map(params![target_entity_id], |r| {
        Ok(CallerDetail {
            entity_id: r.get(0)?,
            name: r.get(1)?,
            qualified_name: r.get(2)?,
            file_path: r.get(3)?,
            line_start: r.get(4)?,
            entity_type: r.get(5)?,
            signature: r.get(6)?,
        })
    })?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row?);
    }
    Ok(out)
}

/// BFS callers up to `depth` levels (clamped 1..=3), cycle-safe via a
/// visited set seeded with the target, capped at 100 results. Ordered
/// by (depth, file_path, line_start).
pub fn get_callers_depth(
    conn: &Connection,
    target_entity_id: &str,
    depth: u32,
) -> Result<Vec<CallerDetail>, rusqlite::Error> {
    let max_depth = depth.clamp(1, 3);
    let mut visited: HashSet<String> = HashSet::from([target_entity_id.to_string()]);
    let mut frontier = vec![target_entity_id.to_string()];
    let mut out: Vec<CallerDetail> = Vec::new();
    for _level in 1..=max_depth {
        if frontier.is_empty() || out.len() >= 100 {
            break;
        }
        let mut level_out: Vec<CallerDetail> = Vec::new();
        let mut next_frontier: Vec<String> = Vec::new();
        for id in &frontier {
            for caller in direct_callers(conn, id)? {
                if visited.insert(caller.entity_id.clone()) {
                    next_frontier.push(caller.entity_id.clone());
                    level_out.push(caller);
                }
            }
        }
        level_out.sort_by(|a, b| {
            a.file_path
                .cmp(&b.file_path)
                .then_with(|| a.line_start.cmp(&b.line_start))
                .then_with(|| a.entity_id.cmp(&b.entity_id))
        });
        for caller in level_out {
            if out.len() >= 100 {
                break;
            }
            out.push(caller);
        }
        frontier = next_frontier;
    }
    Ok(out)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;

    fn insert_entity(conn: &Connection, id: &str, name: &str, qname: &str, file: &str, line: i64) {
        conn.execute(
            "INSERT INTO code_entities (entity_id, name, qualified_name, entity_type,
                 file_path, line_start, line_end, language, signature, body_hash,
                 doc_comment, indexed_at, git_commit)
             VALUES (?1, ?2, ?3, 'Function', ?4, ?5, ?5, 'rust', 'pub fn x()', 'h', NULL, 0, 'test')",
            params![id, name, qname, file, line],
        )
        .unwrap();
    }

    fn insert_edge(conn: &Connection, from_id: &str, to_id: &str, from_q: &str, to_q: &str) {
        conn.execute(
            "INSERT INTO entity_edges (edge_id, from_entity_id, to_entity_id,
                 from_qualified_name, to_qualified_name, edge_type, weight, git_commit)
             VALUES (?1, ?2, ?3, ?4, ?5, 'Calls', 1.0, 'test')",
            params![format!("e-{from_id}-{to_id}"), from_id, to_id, from_q, to_q],
        )
        .unwrap();
    }

    fn temp_db(tag: &str) -> (std::path::PathBuf, Connection) {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "agent-callers-{tag}-{}-{nanos}.db",
            std::process::id()
        ));
        (path.clone(), agent_core::db::open(&path).unwrap())
    }

    /// Guide test 8 — depth-1 callers exactness.
    #[test]
    fn depth1_callers_exact() {
        let (path, conn) = temp_db("d1");
        insert_entity(
            &conn,
            "auth1",
            "authenticate",
            "api::auth::authenticate",
            "src/api.rs",
            28,
        );
        insert_entity(
            &conn,
            "val1",
            "validate",
            "auth::token::validate",
            "src/token.rs",
            42,
        );
        insert_edge(
            &conn,
            "auth1",
            "val1",
            "api::auth::authenticate",
            "auth::token::validate",
        );
        let callers = get_callers_depth(&conn, "val1", 1).unwrap();
        assert_eq!(callers.len(), 1);
        assert_eq!(callers[0].entity_id, "auth1");
        assert_eq!(callers[0].name, "authenticate");
        assert_eq!(callers[0].qualified_name, "api::auth::authenticate");
        assert_eq!(callers[0].file_path, "src/api.rs");
        assert_eq!(callers[0].line_start, 28);
        let none = get_callers_depth(&conn, "auth1", 1).unwrap();
        assert!(none.is_empty());
        drop(conn);
        let _ = std::fs::remove_file(&path);
    }

    /// Guide test 9 — depth-2 traversal with cycle A→B→C→A: B (direct)
    /// and A (depth 2) returned; C (target, revisited) excluded.
    #[test]
    fn depth2_callers_cycle_safe() {
        let (path, conn) = temp_db("cycle");
        insert_entity(&conn, "a", "fa", "m::fa", "src/a.rs", 1);
        insert_entity(&conn, "b", "fb", "m::fb", "src/b.rs", 1);
        insert_entity(&conn, "c", "fc", "m::fc", "src/c.rs", 1);
        insert_edge(&conn, "a", "b", "m::fa", "m::fb");
        insert_edge(&conn, "b", "c", "m::fb", "m::fc");
        insert_edge(&conn, "c", "a", "m::fc", "m::fa");
        let callers = get_callers_depth(&conn, "c", 2).unwrap();
        let ids: Vec<&str> = callers.iter().map(|c| c.entity_id.as_str()).collect();
        assert_eq!(ids, ["b", "a"]);
        // Depth 3 still terminates and agrees (cycle fully visited).
        let deep = get_callers_depth(&conn, "c", 3).unwrap();
        let deep_ids: Vec<&str> = deep.iter().map(|c| c.entity_id.as_str()).collect();
        assert_eq!(deep_ids, ["b", "a"]);
        drop(conn);
        let _ = std::fs::remove_file(&path);
    }
}
