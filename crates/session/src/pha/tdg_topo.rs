//! TDG topological helpers (sub-phase 3.5, split from tdg.rs for
//! the ≤400-line rule): Kahn verification, cycle extraction,
//! parallel-group levels, critical chain.

use std::collections::{BTreeSet, HashMap, HashSet};

fn model_order_valid(
    model: &[u32],
    all_ids: &BTreeSet<u32>,
    deps: &HashMap<u32, Vec<u32>>,
) -> bool {
    if model.len() != all_ids.len() {
        return false;
    }
    let positions: HashMap<u32, usize> = model
        .iter()
        .enumerate()
        .map(|(index, id)| (*id, index))
        .collect();
    if positions.keys().any(|id| !all_ids.contains(id)) {
        return false;
    }
    deps.iter().all(|(from, waited_for)| {
        waited_for.iter().all(|to| {
            positions
                .get(to)
                .zip(positions.get(from))
                .is_some_and(|(to_pos, from_pos)| to_pos < from_pos)
        })
    })
}

/// Stage 3 result: (order, cyclic_groups, intra-cycle DependsOn
/// edge indexes to drop).
pub(super) type TopoOutcome = (Vec<u32>, Vec<Vec<u32>>, HashSet<(u32, u32)>);

/// Stage 3: Kahn topological verification.
pub(super) fn verify_topology(
    model: &[u32],
    all_ids: &BTreeSet<u32>,
    deps: &HashMap<u32, Vec<u32>>,
) -> TopoOutcome {
    if model_order_valid(model, all_ids, deps) {
        return (model.to_vec(), Vec::new(), HashSet::new());
    }
    log::warn!("PLAN TDG model topological_order invalid; recomputing");
    let mut unmet: HashMap<u32, usize> = all_ids
        .iter()
        .map(|id| (*id, deps.get(id).map_or(0, Vec::len)))
        .collect();
    let mut dependents: HashMap<u32, Vec<u32>> = HashMap::new();
    for (from, waited_for) in deps {
        for to in waited_for {
            dependents.entry(*to).or_default().push(*from);
        }
    }
    let mut ready: BTreeSet<u32> = unmet
        .iter()
        .filter(|(_, count)| **count == 0)
        .map(|(id, _)| *id)
        .collect();
    let mut order = Vec::with_capacity(all_ids.len());
    while let Some(id) = ready.iter().next().copied() {
        ready.remove(&id);
        order.push(id);
        if let Some(waiting) = dependents.get(&id) {
            for dependent in waiting {
                if let Some(count) = unmet.get_mut(dependent) {
                    *count = count.saturating_sub(1);
                    if *count == 0 {
                        ready.insert(*dependent);
                    }
                }
            }
        }
    }
    if order.len() == all_ids.len() {
        return (order, Vec::new(), HashSet::new());
    }
    let processed: HashSet<u32> = order.iter().copied().collect();
    let cyclic: Vec<u32> = all_ids
        .iter()
        .copied()
        .filter(|id| !processed.contains(id))
        .collect();
    log::warn!(
        "PLAN TDG circular dependency detected: nodes {cyclic:?}; intra-cycle edges removed"
    );
    let in_cycle: HashSet<u32> = cyclic.iter().copied().collect();
    let mut drop_edges: HashSet<(u32, u32)> = HashSet::new();
    for (from, waited_for) in deps {
        if !in_cycle.contains(from) {
            continue;
        }
        for to in waited_for {
            if in_cycle.contains(to) {
                drop_edges.insert((*from, *to));
            }
        }
    }
    order.extend(cyclic.iter().copied());
    (order, vec![cyclic], drop_edges)
}

/// Stage 4: verify model parallel groups; recompute by topo
/// level when the independence/coverage checks fail.
pub(super) fn verify_parallel_groups(
    model: &[Vec<u32>],
    all_ids: &BTreeSet<u32>,
    deps: &HashMap<u32, Vec<u32>>,
    topo: &[u32],
) -> Vec<Vec<u32>> {
    let covered: Vec<u32> = model.iter().flatten().copied().collect();
    let coverage_ok = covered.len() == all_ids.len()
        && HashSet::<u32>::from_iter(covered.iter().copied()).len() == all_ids.len();
    let group_of: HashMap<u32, usize> = model
        .iter()
        .enumerate()
        .flat_map(|(index, group)| group.iter().map(move |id| (*id, index)))
        .collect();
    let independent = deps.iter().all(|(from, waited_for)| {
        waited_for
            .iter()
            .all(|to| group_of.get(to) != group_of.get(from))
    });
    if coverage_ok && independent {
        return model.to_vec();
    }
    log::warn!("PLAN TDG parallel_groups invalid; recomputing by topological level");
    let mut level: HashMap<u32, u32> = HashMap::new();
    let mut by_level: HashMap<u32, Vec<u32>> = HashMap::new();
    for id in topo {
        let lvl = deps
            .get(id)
            .and_then(|waited_for| waited_for.iter().filter_map(|to| level.get(to)).max())
            .map_or(0, |max| max + 1);
        level.insert(*id, lvl);
        by_level.entry(lvl).or_default().push(*id);
    }
    let mut levels: Vec<u32> = by_level.keys().copied().collect();
    levels.sort_unstable();
    levels
        .iter()
        .filter_map(|lvl| by_level.get(lvl).cloned())
        .filter(|group| !group.is_empty())
        .collect()
}

/// Longest dependency chain (for `critical_path`) via DP over
/// the verified topological order.
pub(super) fn critical_chain(topo: &[u32], deps: &HashMap<u32, Vec<u32>>) -> Vec<u32> {
    let mut best_len: HashMap<u32, u32> = HashMap::new();
    let mut parent: HashMap<u32, u32> = HashMap::new();
    let mut best_end: Option<u32> = None;
    let mut best = 0u32;
    for id in topo {
        let (len, prev) = deps
            .get(id)
            .and_then(|waited_for| {
                waited_for
                    .iter()
                    .filter_map(|to| best_len.get(to).map(|len| (*len, *to)))
                    .max()
            })
            .map_or((1, None), |(len, to)| (len + 1, Some(to)));
        best_len.insert(*id, len);
        if let Some(prev_id) = prev {
            parent.insert(*id, prev_id);
        }
        if len > best {
            best = len;
            best_end = Some(*id);
        }
    }
    let mut path = Vec::new();
    let mut current = best_end;
    while let Some(id) = current {
        path.push(id);
        current = parent.get(&id).copied();
    }
    path.reverse();
    path
}
