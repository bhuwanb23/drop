//! Topological edit ordering (split from dfpep.rs): Kahn levels
//! become parallel groups, cycle leftovers are grouped, tests are
//! moved last, and complexity/token budget are derived.

use super::*;
use std::collections::{HashMap, HashSet};

pub(super) struct OrderOutcome {
    pub(super) parallel_groups: Vec<Vec<u32>>,
    pub(super) topological_order: Vec<u32>,
    pub(super) cyclic_groups: Vec<Vec<u32>>,
}

/// (complexity, token budget) per guide Test 14 buckets.
pub(super) fn complexity_for(count: usize, communities: usize) -> (TaskComplexity, u32) {
    if count <= 3 && communities <= 1 {
        (TaskComplexity::Simple, 10_000)
    } else if count <= 10 && communities <= 2 {
        (TaskComplexity::Moderate, 35_000)
    } else {
        (TaskComplexity::Complex, 100_000)
    }
}

fn is_type_entity(entity_type: &str) -> bool {
    matches!(
        entity_type,
        "Struct" | "Enum" | "Trait" | "Class" | "Interface" | "TypeAlias"
    )
}

/// Assign `topological_position` / `parallel_group_id` to every
/// entity, sort `entities` into edit order, and report the group
/// structure (indices into the sorted vec).
pub(super) fn apply_order(
    conn: &rusqlite::Connection,
    entities: &mut [DFPEPEntity],
    primary_community: u32,
    warnings: &mut Vec<String>,
) -> Result<OrderOutcome, rusqlite::Error> {
    let n = entities.len();
    let index_of: HashMap<String, usize> = entities
        .iter()
        .enumerate()
        .map(|(i, e)| (e.entity_id.clone(), i))
        .collect();
    // Dependency pairs: (dependent, dependency) — dependency first.
    let mut deps: Vec<HashSet<usize>> = vec![HashSet::new(); n];
    let mut dependents_count: Vec<usize> = vec![0; n];
    {
        let mut stmt = conn.prepare(
            "SELECT from_entity_id, to_entity_id FROM entity_edges \
             WHERE to_entity_id IS NOT NULL AND edge_type IN \
             ('Calls', 'Imports', 'Implements', 'Extends', 'References', 'Tests')",
        )?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        let mut pairs: HashSet<(usize, usize)> = HashSet::new();
        for row in rows {
            let (from, to) = row?;
            if let (Some(&f), Some(&t)) = (index_of.get(&from), index_of.get(&to)) {
                if f != t {
                    pairs.insert((f, t));
                }
            }
        }
        for (dependent, dependency) in pairs {
            if deps[dependent].insert(dependency) {
                dependents_count[dependency] += 1;
            }
        }
    }
    // Kahn levels.
    let remaining: Vec<HashSet<usize>> = deps.clone();
    let mut assigned: HashSet<usize> = HashSet::new();
    let mut levels: Vec<Vec<usize>> = Vec::new();
    loop {
        let mut level: Vec<usize> = (0..n)
            .filter(|&i| {
                !assigned.contains(&i) && remaining[i].iter().all(|d| assigned.contains(d))
            })
            .collect();
        if level.is_empty() {
            break;
        }
        level.sort_by(|&a, &b| {
            let (ea, eb) = (&entities[a], &entities[b]);
            let ka = (
                !is_type_entity(&ea.entity_type),
                ea.community_id != primary_community,
                std::cmp::Reverse(dependents_count[a]),
                ea.qualified_name.clone(),
            );
            let kb = (
                !is_type_entity(&eb.entity_type),
                eb.community_id != primary_community,
                std::cmp::Reverse(dependents_count[b]),
                eb.qualified_name.clone(),
            );
            ka.cmp(&kb)
        });
        for &i in &level {
            assigned.insert(i);
        }
        levels.push(level);
    }
    // Cycle leftovers: weakly-connected components of the remainder.
    let leftover: Vec<usize> = (0..n).filter(|i| !assigned.contains(i)).collect();
    let mut cyclic_groups_idx: Vec<Vec<usize>> = Vec::new();
    if !leftover.is_empty() {
        let leftover_set: HashSet<usize> = leftover.iter().copied().collect();
        let mut parent: HashMap<usize, usize> = leftover.iter().map(|&i| (i, i)).collect();
        fn find(parent: &mut HashMap<usize, usize>, mut x: usize) -> usize {
            while parent[&x] != x {
                let p = parent[&x];
                parent.insert(x, parent[&p]);
                x = p;
            }
            x
        }
        for &i in &leftover {
            for &d in &deps[i] {
                if leftover_set.contains(&d) {
                    let (ra, rb) = (find(&mut parent, i), find(&mut parent, d));
                    if ra != rb {
                        parent.insert(ra, rb);
                    }
                }
            }
        }
        let mut components: HashMap<usize, Vec<usize>> = HashMap::new();
        for &i in &leftover {
            let root = find(&mut parent, i);
            components.entry(root).or_default().push(i);
        }
        let mut groups: Vec<Vec<usize>> = components.into_values().collect();
        for group in &mut groups {
            group.sort_by(|&a, &b| entities[a].qualified_name.cmp(&entities[b].qualified_name));
        }
        groups.sort_by(|a, b| {
            entities[a[0]]
                .qualified_name
                .cmp(&entities[b[0]].qualified_name)
        });
        for group in &groups {
            let names: Vec<String> = group
                .iter()
                .map(|&i| entities[i].qualified_name.clone())
                .collect();
            warnings.push(format!(
                "Circular dependency detected: {} — these must be edited together",
                names.join(", ")
            ));
        }
        cyclic_groups_idx = groups;
    }
    // Tests last: pull test entities out of their levels into one
    // final group (cyclic members stay put).
    let cyclic_members: HashSet<usize> = cyclic_groups_idx
        .iter()
        .flat_map(|g| g.iter().copied())
        .collect();
    let mut test_group: Vec<usize> = Vec::new();
    for level in &mut levels {
        let mut kept: Vec<usize> = Vec::new();
        for &i in level.iter() {
            if entities[i].is_test && !cyclic_members.contains(&i) {
                test_group.push(i);
            } else {
                kept.push(i);
            }
        }
        *level = kept;
    }
    levels.retain(|l| !l.is_empty());
    let mut final_groups: Vec<Vec<usize>> = levels;
    final_groups.extend(cyclic_groups_idx.iter().cloned());
    if !test_group.is_empty() {
        final_groups.push(test_group);
    }
    // Assign positions, then sort entities into edit order.
    let mut position_of: HashMap<usize, u32> = HashMap::new();
    let mut pos: u32 = 0;
    for (gid, group) in final_groups.iter().enumerate() {
        for &i in group {
            position_of.insert(i, pos);
            entities[i].topological_position = pos;
            entities[i].parallel_group_id = gid as u32;
            pos += 1;
        }
    }
    let group_positions: Vec<Vec<u32>> = final_groups
        .iter()
        .map(|g| g.iter().map(|&i| position_of[&i]).collect())
        .collect();
    let cyclic_positions: Vec<Vec<u32>> = cyclic_groups_idx
        .iter()
        .map(|g| g.iter().map(|&i| position_of[&i]).collect())
        .collect();
    entities.sort_by_key(|e| e.topological_position);
    Ok(OrderOutcome {
        topological_order: (0..n as u32).collect(),
        parallel_groups: group_positions,
        cyclic_groups: cyclic_positions,
    })
}
