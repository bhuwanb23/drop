//! Direction queries, hub detection, and tier classification
//! (split from traverse.rs for the <=400-line rule).

use super::*;
use std::collections::HashMap;

fn edge_type_of(db_value: &str) -> EdgeType {
    match db_value {
        "Calls" => EdgeType::Calls,
        "Imports" => EdgeType::Imports,
        "Implements" => EdgeType::Implements,
        "Tests" => EdgeType::Tests,
        "Extends" => EdgeType::Extends,
        "Uses" => EdgeType::Uses,
        "Migrates" => EdgeType::Migrates,
        _ => EdgeType::References,
    }
}

pub(super) struct Neighbor {
    pub(super) entity_id: String,
    pub(super) edge_type: EdgeType,
    pub(super) confidence: f32,
}

/// The five direction queries. Callers (and the other reverse
/// directions) ride `idx_entity_edges_to_type` (v12); Dependencies
/// rides `idx_entity_edges_from_type`.
pub(super) fn neighbors(
    conn: &rusqlite::Connection,
    direction: TraversalDirection,
    entity_id: &str,
) -> Result<Vec<Neighbor>, rusqlite::Error> {
    let (sql, edge_idx): (&str, usize) = match direction {
        TraversalDirection::Callers => (
            "SELECT ee.from_entity_id, ee.confidence FROM entity_edges ee \
             WHERE ee.to_entity_id = ?1 AND ee.edge_type = 'Calls' \
             AND ee.from_entity_id IS NOT NULL ORDER BY ee.weight DESC",
            99,
        ),
        TraversalDirection::Implementors => (
            "SELECT ee.from_entity_id, ee.confidence, ee.edge_type FROM entity_edges ee \
             WHERE ee.to_entity_id = ?1 AND ee.edge_type IN ('Implements', 'Extends') \
             AND ee.from_entity_id IS NOT NULL ORDER BY ee.weight DESC",
            2,
        ),
        TraversalDirection::TypeUsers => (
            "SELECT ee.from_entity_id, ee.confidence FROM entity_edges ee \
             WHERE ee.to_entity_id = ?1 AND ee.edge_type = 'References' \
             AND ee.from_entity_id IS NOT NULL ORDER BY ee.weight DESC",
            99,
        ),
        TraversalDirection::Dependencies => (
            "SELECT ee.to_entity_id, ee.confidence FROM entity_edges ee \
             WHERE ee.from_entity_id = ?1 AND ee.edge_type = 'Calls' \
             AND ee.to_entity_id IS NOT NULL ORDER BY ee.weight DESC",
            99,
        ),
        TraversalDirection::Tests => (
            "SELECT ee.from_entity_id, ee.confidence, ee.edge_type FROM entity_edges ee \
             JOIN code_entities ce ON ce.entity_id = ee.from_entity_id \
             WHERE ee.to_entity_id = ?1 \
             AND (ee.edge_type = 'Tests' OR (ee.edge_type = 'Calls' AND ce.is_test = 1)) \
             AND ee.from_entity_id IS NOT NULL ORDER BY ee.weight DESC",
            2,
        ),
    };
    let default_edge = match direction {
        TraversalDirection::Callers | TraversalDirection::Dependencies => EdgeType::Calls,
        TraversalDirection::TypeUsers => EdgeType::References,
        _ => EdgeType::Tests,
    };
    let mut stmt = conn.prepare(sql)?;
    let rows = stmt.query_map([entity_id], |r| {
        let id: String = r.get(0)?;
        let confidence: f64 = r.get(1)?;
        let edge = if edge_idx == 2 {
            edge_type_of(&r.get::<_, String>(2)?)
        } else {
            default_edge
        };
        Ok(Neighbor {
            entity_id: id,
            edge_type: edge,
            confidence: confidence as f32,
        })
    })?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row?);
    }
    Ok(out)
}

/// Hub = outgoing edges reach more than `threshold` distinct
/// foreign communities.
pub(super) fn is_hub(
    conn: &rusqlite::Connection,
    entity_id: &str,
    community_id: u32,
    threshold: u32,
    cache: &mut HashMap<String, bool>,
) -> Result<bool, rusqlite::Error> {
    if let Some(h) = cache.get(entity_id) {
        return Ok(*h);
    }
    let count: i64 = conn.query_row(
        "SELECT COUNT(DISTINCT c.community_id) FROM entity_edges ee \
         JOIN code_entities c ON c.entity_id = ee.to_entity_id \
         WHERE ee.from_entity_id = ?1 AND c.community_id IS NOT NULL \
         AND c.community_id != ?2",
        rusqlite::params![entity_id, i64::from(community_id)],
        |r| r.get(0),
    )?;
    let hub = count > i64::from(threshold);
    cache.insert(entity_id.to_string(), hub);
    Ok(hub)
}

pub(super) fn classify(
    direction: TraversalDirection,
    depth: u32,
    hub: bool,
    name: &str,
    parent_name: &str,
) -> (DependencyTier, ChangeReason, String) {
    if hub {
        return (
            DependencyTier::C,
            match direction {
                TraversalDirection::Callers => {
                    if depth == 1 {
                        ChangeReason::DirectCallerUpdate
                    } else {
                        ChangeReason::IndirectCallerUpdate(depth)
                    }
                }
                TraversalDirection::Implementors => ChangeReason::ImplementorUpdate,
                TraversalDirection::TypeUsers => ChangeReason::TypeUserUpdate,
                TraversalDirection::Dependencies => ChangeReason::DependencyReview,
                TraversalDirection::Tests => ChangeReason::TestUpdate,
            },
            format!(
                "{name} is a hub entity (many cross-community links) — may be affected; traversal not expanded through it"
            ),
        );
    }
    match direction {
        TraversalDirection::Callers => {
            if depth == 1 {
                (
                    DependencyTier::A,
                    ChangeReason::DirectCallerUpdate,
                    format!("{name} calls {parent_name} — update call site for the changed signature"),
                )
            } else {
                (
                    DependencyTier::B,
                    ChangeReason::IndirectCallerUpdate(depth),
                    format!("{name} calls {parent_name} (depth {depth} from primary) — review call site"),
                )
            }
        }
        TraversalDirection::Implementors => (
            DependencyTier::A,
            ChangeReason::ImplementorUpdate,
            format!("{name} implements {parent_name} — update for the changed trait/interface"),
        ),
        TraversalDirection::TypeUsers => (
            DependencyTier::B,
            ChangeReason::TypeUserUpdate,
            format!("{name} references {parent_name} as a type — review field/type usage"),
        ),
        TraversalDirection::Dependencies => (
            DependencyTier::C,
            ChangeReason::DependencyReview,
            format!("{name} is called by {parent_name} — check for orphaned use after deletion/replacement"),
        ),
        TraversalDirection::Tests => (
            DependencyTier::B,
            ChangeReason::TestUpdate,
            format!("{name} tests {parent_name} — verify expectations still hold"),
        ),
    }
}

pub(super) const DIRECTIONS: [TraversalDirection; 5] = [
    TraversalDirection::Callers,
    TraversalDirection::Implementors,
    TraversalDirection::TypeUsers,
    TraversalDirection::Dependencies,
    TraversalDirection::Tests,
];
