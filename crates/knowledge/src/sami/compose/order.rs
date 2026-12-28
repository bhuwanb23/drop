//! Topological ordering + compose_all (split from compose.rs).

use super::*;
use crate::sami::parse::{parse_file, ParsedFile};
use crate::sami::{DbDialect, MigrationFileRecord};
use std::collections::{BTreeSet, HashMap, HashSet};

/// Result of the topological ordering pass (record indices).
#[derive(Debug, Default)]
pub struct TopoOutcome {
    /// Records in application order (up migrations only).
    pub order: Vec<usize>,
    /// Records skipped: a predecessor version is absent.
    pub orphans: Vec<usize>,
    /// Records excluded for dependency cycles.
    pub cycle: Vec<usize>,
}

/// Kahn's algorithm over predecessor edges; ready queue ordered by
/// `(version_order, relative_path)` tiebreak. Orphans (any missing
/// predecessor) are excluded first; leftovers are the cycle set.
pub fn topo_order(records: &[MigrationFileRecord]) -> TopoOutcome {
    let up: Vec<usize> = records
        .iter()
        .enumerate()
        .filter(|(_, r)| r.is_up)
        .map(|(i, _)| i)
        .collect();
    let resolve = |from: usize, pred: &str| -> Vec<usize> {
        let framework = records[from].framework;
        let same: Vec<usize> = up
            .iter()
            .copied()
            .filter(|&i| records[i].version_string == pred && records[i].framework == framework)
            .collect();
        if !same.is_empty() {
            return same;
        }
        up.iter()
            .copied()
            .filter(|&i| records[i].version_string == pred)
            .collect()
    };
    let mut edges: HashMap<usize, HashSet<usize>> = HashMap::new();
    let mut orphans: Vec<usize> = Vec::new();
    for &i in &up {
        let mut preds: HashSet<usize> = HashSet::new();
        let mut orphan = false;
        for pred in &records[i].predecessors {
            let targets = resolve(i, pred);
            if targets.is_empty() {
                orphan = true;
            }
            preds.extend(targets);
        }
        preds.remove(&i);
        if orphan {
            orphans.push(i);
        } else {
            edges.insert(i, preds);
        }
    }
    let orphan_set: HashSet<usize> = orphans.iter().copied().collect();
    let mut indegree: HashMap<usize, usize> = edges
        .iter()
        .map(|(i, p)| (*i, p.iter().filter(|x| !orphan_set.contains(x)).count()))
        .collect();
    let mut successors: HashMap<usize, Vec<usize>> = HashMap::new();
    for (i, preds) in &edges {
        for p in preds {
            if !orphan_set.contains(p) {
                successors.entry(*p).or_default().push(*i);
            }
        }
    }
    let key = |i: usize| {
        (
            records[i].version_order,
            records[i].relative_path.clone(),
            i,
        )
    };
    let mut ready: BTreeSet<(i64, String, usize)> = edges
        .keys()
        .filter(|i| indegree.get(i).copied().unwrap_or(0) == 0)
        .map(|&i| key(i))
        .collect();
    let mut order: Vec<usize> = Vec::new();
    while let Some((_, _, node)) = ready.pop_first() {
        order.push(node);
        if let Some(succs) = successors.get(&node) {
            for &s in succs {
                if let Some(d) = indegree.get_mut(&s) {
                    *d = d.saturating_sub(1);
                    if *d == 0 {
                        ready.insert(key(s));
                    }
                }
            }
        }
    }
    let done: HashSet<usize> = order.iter().copied().collect();
    let cycle: Vec<usize> = edges
        .keys()
        .copied()
        .filter(|i| !done.contains(i))
        .collect();
    TopoOutcome {
        order,
        orphans,
        cycle,
    }
}

/// Outcome of composing all up migrations (paths, for stats/logs).
#[derive(Debug, Default)]
pub struct ComposeReport {
    pub applied: Vec<String>,
    pub orphans: Vec<String>,
    pub cycle: Vec<String>,
    pub parse_errors: usize,
    /// Parsed statements per applied record index (lock risk +
    /// operations summaries at write time).
    pub parsed: Vec<(usize, ParsedFile)>,
}

/// Parse + apply every up migration in topological order.
/// Down records are inventory-only (reversibility), never applied.
pub fn compose_all(
    records: &[MigrationFileRecord],
    dialect: DbDialect,
) -> (MutableSchema, ComposeReport) {
    let topo = topo_order(records);
    let mut schema = MutableSchema::new();
    let mut report = ComposeReport {
        orphans: topo
            .orphans
            .iter()
            .map(|&i| records[i].relative_path.clone())
            .collect(),
        cycle: topo
            .cycle
            .iter()
            .map(|&i| records[i].relative_path.clone())
            .collect(),
        ..ComposeReport::default()
    };
    for &i in &topo.orphans {
        log::warn!(
            "sami: orphaned migration {} (predecessor not found) — skipped",
            records[i].relative_path
        );
    }
    if !topo.cycle.is_empty() {
        log::error!(
            "sami: migration dependency cycle detected: {} — cyclic migrations skipped",
            report.cycle.join(", ")
        );
    }
    for &idx in &topo.order {
        let parsed = parse_file(&records[idx], dialect);
        report.parse_errors += parsed.parse_errors;
        for stmt in &parsed.statements {
            schema.apply(stmt);
        }
        report.parsed.push((idx, parsed));
        report.applied.push(records[idx].relative_path.clone());
    }
    (schema, report)
}
