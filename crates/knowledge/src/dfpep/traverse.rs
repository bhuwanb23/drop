//! BFS traversal engine (split from dfpep.rs): five direction
//! queries over `entity_edges`, community-bounded depth, hub
//! detection/capping, and tier assignment.

use super::neighbors::{classify, is_hub, neighbors, DIRECTIONS};
use super::*;
use rusqlite::OptionalExtension;
use std::collections::{HashMap, HashSet, VecDeque};

/// Flat `code_entities` row used during traversal.
#[derive(Debug, Clone)]
pub(super) struct RawEntity {
    pub(super) entity_id: String,
    pub(super) qualified_name: String,
    pub(super) entity_type: String,
    pub(super) file_path: String,
    pub(super) language: String,
    pub(super) community_id: u32,
    pub(super) community_name: String,
    pub(super) is_test: bool,
    pub(super) signature: String,
}

pub(super) fn load_entity(
    conn: &rusqlite::Connection,
    entity_id: &str,
) -> Result<Option<RawEntity>, rusqlite::Error> {
    let row = conn
        .query_row(
            "SELECT e.entity_id, e.qualified_name, e.entity_type, e.file_path, \
             e.language, e.community_id, e.is_test, e.signature, c.name \
             FROM code_entities e \
             LEFT JOIN communities c ON c.community_id = e.community_id \
             WHERE e.entity_id = ?1",
            [entity_id],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, Option<i64>>(5)?,
                    r.get::<_, i64>(6)?,
                    r.get::<_, String>(7)?,
                    r.get::<_, Option<String>>(8)?,
                ))
            },
        )
        .optional()?;
    Ok(row.map(|t| {
        let community_id = u32::try_from(t.5.unwrap_or(0)).unwrap_or(0);
        RawEntity {
            entity_id: t.0,
            qualified_name: t.1,
            entity_type: t.2,
            file_path: t.3,
            language: t.4,
            community_id,
            community_name: t
                .8
                .unwrap_or_else(|| community_name_for(conn, community_id)),
            is_test: t.6 != 0,
            signature: t.7,
        }
    }))
}

/// Convert a raw row into a result entity (ordering fields zeroed,
/// assigned later by `order`).
pub(super) fn to_dfpep_entity(
    raw: &RawEntity,
    tier: DependencyTier,
    reason: ChangeReason,
    description: String,
    depth: u32,
    edge_type: EdgeType,
    confidence: f32,
) -> DFPEPEntity {
    DFPEPEntity {
        entity_id: raw.entity_id.clone(),
        qualified_name: raw.qualified_name.clone(),
        entity_type: raw.entity_type.clone(),
        file_path: PathBuf::from(&raw.file_path),
        language: language_of(&raw.language),
        community_id: raw.community_id,
        community_name: raw.community_name.clone(),
        dependency_tier: tier,
        must_edit: tier == DependencyTier::A && confidence >= 0.7,
        change_reason: reason,
        change_reason_description: description,
        topological_position: 0,
        parallel_group_id: 0,
        depth_from_primary: depth,
        leading_edge_type: edge_type,
        leading_edge_confidence: confidence,
        signature: raw.signature.clone(),
        is_test: raw.is_test,
    }
}

struct TraversalNode {
    entity_id: String,
    depth: u32,
    cross_hops: u32,
    primary_community: u32,
    intent: ChangeIntent,
    is_primary: bool,
    /// Do not expand this node at all (depth-1 cap leaf).
    leaf: bool,
    /// Expand this node, but cap its children as leaves
    /// (hub primary semantics).
    cap_children: bool,
}

/// Breadth-first walk from the primary seeds. First visit (minimum
/// depth) wins; Directions 2–5 expand only from primaries, Callers
/// from any node within the community depth budgets.
pub(super) fn bfs(
    conn: &rusqlite::Connection,
    seeds: &[Seed],
    config: &DFPEPConfig,
    warnings: &mut Vec<String>,
) -> Result<Vec<DFPEPEntity>, rusqlite::Error> {
    let mut visited: HashSet<String> = HashSet::new();
    let mut qnames: HashMap<String, String> = HashMap::new();
    let mut hub_cache: HashMap<String, bool> = HashMap::new();
    let mut out: Vec<DFPEPEntity> = Vec::new();
    let mut queue: VecDeque<TraversalNode> = VecDeque::new();

    for seed in seeds {
        if visited.contains(&seed.entity_id) {
            continue;
        }
        let raw = load_entity(conn, &seed.entity_id)?;
        match raw {
            Some(raw) => {
                visited.insert(seed.entity_id.clone());
                qnames.insert(raw.entity_id.clone(), raw.qualified_name.clone());
                let hub = is_hub(
                    conn,
                    &raw.entity_id,
                    raw.community_id,
                    config.hub_threshold,
                    &mut hub_cache,
                )?;
                if hub {
                    warnings.push(format!(
                        "Hub entity detected: {} — direct neighbors only, traversal capped",
                        raw.qualified_name
                    ));
                }
                let mut entity = to_dfpep_entity(
                    &raw,
                    DependencyTier::A,
                    ChangeReason::PrimaryTarget,
                    format!("Primary entity ({})", seed.intent.as_str()),
                    0,
                    EdgeType::Calls,
                    1.0,
                );
                entity.must_edit = true;
                out.push(entity);
                if seed.intent != ChangeIntent::AddEntity {
                    queue.push_back(TraversalNode {
                        entity_id: raw.entity_id.clone(),
                        depth: 0,
                        cross_hops: 0,
                        primary_community: raw.community_id,
                        intent: seed.intent,
                        is_primary: true,
                        leaf: false,
                        cap_children: hub,
                    });
                }
            }
            None => {
                if seed.intent == ChangeIntent::AddEntity {
                    visited.insert(seed.entity_id.clone());
                    qnames.insert(seed.entity_id.clone(), seed.entity_id.clone());
                    out.push(DFPEPEntity {
                        entity_id: seed.entity_id.clone(),
                        qualified_name: seed.entity_id.clone(),
                        entity_type: "Function".to_string(),
                        file_path: PathBuf::new(),
                        language: Language::Unknown,
                        community_id: 0,
                        community_name: "isolated".to_string(),
                        dependency_tier: DependencyTier::A,
                        must_edit: true,
                        change_reason: ChangeReason::PrimaryTarget,
                        change_reason_description: "New entity to be created (AddEntity)"
                            .to_string(),
                        topological_position: 0,
                        parallel_group_id: 0,
                        depth_from_primary: 0,
                        leading_edge_type: EdgeType::Calls,
                        leading_edge_confidence: 1.0,
                        signature: String::new(),
                        is_test: false,
                    });
                } else {
                    warnings.push(format!("Primary entity not found: {}", seed.entity_id));
                }
            }
        }
    }

    while let Some(node) = queue.pop_front() {
        if node.leaf {
            continue;
        }
        let flags = node.intent.directions();
        let parent_name = qnames
            .get(&node.entity_id)
            .cloned()
            .unwrap_or_else(|| node.entity_id.clone());
        for (idx, direction) in DIRECTIONS.iter().enumerate() {
            if !flags[idx] {
                continue;
            }
            if *direction != TraversalDirection::Callers && !node.is_primary {
                continue;
            }
            for nb in neighbors(conn, *direction, &node.entity_id)? {
                if visited.contains(&nb.entity_id) {
                    continue;
                }
                let Some(raw) = load_entity(conn, &nb.entity_id)? else {
                    continue;
                };
                let cross_hops = if node.cross_hops > 0 {
                    node.cross_hops + 1
                } else if raw.community_id != node.primary_community {
                    1
                } else {
                    0
                };
                let depth = node.depth + 1;
                if cross_hops == 0 && depth > config.within_community_depth {
                    continue;
                }
                if cross_hops > 0 && cross_hops > config.across_community_depth {
                    continue;
                }
                visited.insert(nb.entity_id.clone());
                qnames.insert(raw.entity_id.clone(), raw.qualified_name.clone());
                let hub = is_hub(
                    conn,
                    &raw.entity_id,
                    raw.community_id,
                    config.hub_threshold,
                    &mut hub_cache,
                )?;
                if hub {
                    warnings.push(format!(
                        "Hub entity detected: {} — classified Tier C, traversal not expanded",
                        raw.qualified_name
                    ));
                }
                let (tier, reason, desc) =
                    classify(*direction, depth, hub, &raw.qualified_name, &parent_name);
                out.push(to_dfpep_entity(
                    &raw,
                    tier,
                    reason,
                    desc,
                    depth,
                    nb.edge_type,
                    nb.confidence,
                ));
                if !hub {
                    queue.push_back(TraversalNode {
                        entity_id: raw.entity_id.clone(),
                        depth,
                        cross_hops,
                        primary_community: node.primary_community,
                        intent: node.intent,
                        is_primary: false,
                        leaf: node.cap_children,
                        cap_children: false,
                    });
                }
            }
        }
    }
    Ok(out)
}
