//! Louvain community detection over the entity edge graph (sub-phase 1.7).
//!
//! Hand-rolled and deterministic: no graph crates in the workspace, and
//! identical inputs must produce bit-identical assignments. The pipeline
//! mirrors the guide spec:
//!
//! 1. Directed edges become an undirected weighted graph with per-type
//!    multipliers (Implements/Extends ×2.0, Calls ×1.5, Imports ×0.5,
//!    Tests ×0.3, References ×0.8, unknown ×1.0); self-loops are skipped
//!    and directed pairs are summed into a single undirected weight.
//! 2. The graph is stored as CSR with adjacency sorted by neighbor index.
//!    Zero-degree entities are "isolated" (community 0) and excluded.
//! 3. Each connected component runs Louvain independently: local moving
//!    with resolution γ (ΔQ ∝ k_v,C − γ·Σ_C·k_v/(2m), ties → smallest
//!    community label, move iff gain > 0) alternating with aggregation
//!    into super-nodes until a level produces no moves. Total sweeps are
//!    hard-capped at 100.
//! 4. Community labels are renumbered deterministically by smallest
//!    member index (components processed in ascending node order), with
//!    0 reserved for isolated entities. Labels are NOT stable across
//!    rebuilds — consumers must read current values.
//!
//! Modularity follows the guide: Q = Σ_c [e_c/m − (d_c/2m)²] over the
//! final partition (γ applies to detection, not to reported Q).

use std::collections::HashMap;

/// Hard cap on total local-moving sweeps across all levels/components.
const MAX_SWEEPS: u32 = 100;

/// One entity as seen by detection: stable id, qualified name, language.
#[derive(Debug, Clone)]
pub struct EntityRef {
    pub entity_id: String,
    pub qualified_name: String,
    pub language: String,
}

/// One directed edge row: entity indices into the entity slice (which the
/// caller supplies sorted by entity_id), edge type, and DB weight
/// (before the detection multiplier is applied).
#[derive(Debug, Clone)]
pub struct DirectedEdgeInput {
    pub from: usize,
    pub to: usize,
    pub edge_type: String,
    pub weight: f32,
}

/// Per-community structural stats from [`detect`] (naming adds the
/// display fields on top of these).
#[derive(Debug, Clone)]
pub struct CommunityInfo {
    pub community_id: u32,
    /// Global entity indices, ascending.
    pub members: Vec<usize>,
    /// Sum of undirected weights of edges inside the community (once).
    pub internal_weight: f32,
    /// Sum of undirected weights of edges crossing the boundary.
    pub external_weight: f32,
    /// e_c/m − (d_c/2m)² for this community.
    pub modularity_contribution: f32,
}

/// Full detection output.
#[derive(Debug, Clone)]
pub struct Detection {
    /// Community id per entity (0 = isolated).
    pub assignment: Vec<u32>,
    /// Overall modularity Q of the partition.
    pub modularity: f32,
    /// Total local-moving sweeps performed (across levels/components).
    pub sweeps: u32,
    /// One entry per community id, starting with isolated (0).
    pub communities: Vec<CommunityInfo>,
}

/// Edge-type multiplier applied before undirected summation.
fn edge_multiplier(edge_type: &str) -> f32 {
    match edge_type {
        "Implements" | "Extends" => 2.0,
        "Calls" => 1.5,
        "Imports" => 0.5,
        "Tests" => 0.3,
        "References" => 0.8,
        _ => 1.0,
    }
}

/// Weighted undirected graph in CSR form. Adjacency lists are sorted by
/// neighbor index; self-loops (only produced by aggregation) are kept
/// out of the adjacency and stored in `self_loop`.
/// Invariant: `degree[v] = Σ adj weights + 2·self_loop[v]`, and
/// `two_m = Σ degree`.
#[derive(Debug, Clone)]
struct CsrGraph {
    n: usize,
    adj_ptr: Vec<usize>,
    adj_to: Vec<usize>,
    adj_w: Vec<f32>,
    degree: Vec<f32>,
    self_loop: Vec<f32>,
    two_m: f32,
}

impl CsrGraph {
    fn degree_of(&self, v: usize) -> f32 {
        self.degree[v]
    }
}

/// Build the level-0 undirected CSR from directed edge inputs:
/// multipliers applied, self-loops and out-of-range/non-positive edges
/// skipped, directed pairs summed, adjacency sorted by neighbor.
fn build_csr(n: usize, edges: &[DirectedEdgeInput]) -> CsrGraph {
    let mut pair_w: HashMap<(usize, usize), f32> = HashMap::new();
    for e in edges {
        if e.from == e.to || e.from >= n || e.to >= n {
            continue;
        }
        let w = e.weight * edge_multiplier(&e.edge_type);
        if !w.is_finite() || w <= 0.0 {
            continue;
        }
        let key = if e.from < e.to {
            (e.from, e.to)
        } else {
            (e.to, e.from)
        };
        *pair_w.entry(key).or_insert(0.0) += w;
    }
    let mut pairs: Vec<(usize, usize, f32)> =
        pair_w.into_iter().map(|((a, b), w)| (a, b, w)).collect();
    pairs.sort_by_key(|&(a, b, _)| (a, b));
    csr_from_pairs(n, &pairs, &vec![0.0; n])
}

/// Assemble CSR from canonical undirected pairs (a < b, sorted, merged).
/// Adjacency is built by pushing pairs in sorted order — a node's
/// entries where it is the larger endpoint arrive in ascending smaller
/// order but interleaved with its smaller-endpoint entries, so each
/// adjacency list is explicitly sorted by neighbor for determinism.
fn csr_from_pairs(n: usize, pairs: &[(usize, usize, f32)], self_loop: &[f32]) -> CsrGraph {
    let mut adj: Vec<Vec<(usize, f32)>> = vec![Vec::new(); n];
    for &(a, b, w) in pairs {
        adj[a].push((b, w));
        adj[b].push((a, w));
    }
    let mut adj_ptr = Vec::with_capacity(n + 1);
    adj_ptr.push(0usize);
    let mut adj_to = Vec::new();
    let mut adj_w = Vec::new();
    let mut degree = vec![0.0f32; n];
    for (v, list) in adj.iter_mut().enumerate() {
        list.sort_by_key(|&(to, _)| to);
        for &(to, w) in list.iter() {
            adj_to.push(to);
            adj_w.push(w);
            degree[v] += w;
        }
        adj_ptr.push(adj_to.len());
    }
    let mut two_m = 0.0f32;
    for v in 0..n {
        degree[v] += 2.0 * self_loop[v];
        two_m += degree[v];
    }
    CsrGraph {
        n,
        adj_ptr,
        adj_to,
        adj_w,
        degree,
        self_loop: self_loop.to_vec(),
        two_m,
    }
}

/// Renumber labels 0..k by smallest member index (scan nodes ascending;
/// first occurrence of a label gets the next sequential id).
fn renumber_by_min_member(labels: &[u32]) -> Vec<u32> {
    let mut map: HashMap<u32, u32> = HashMap::new();
    let mut next = 0u32;
    labels
        .iter()
        .map(|&l| {
            *map.entry(l).or_insert_with(|| {
                let id = next;
                next += 1;
                id
            })
        })
        .collect()
}

/// One local-moving phase on `g`. Nodes are visited in ascending index
/// order; each is detached, scored against every neighboring community
/// (gain = k_v,C − γ·Σ_C·k_v/(2m), Σ measured after detaching v), and
/// inserted into the argmax community (ties → smallest label) iff the
/// best gain is > 0, otherwise it returns to its previous community.
/// Sweeps repeat until a full sweep moves nothing or the global cap
/// [`MAX_SWEEPS`] is reached. Returns the partition renumbered by
/// smallest member, and whether it differs from the initial partition.
fn local_moving(
    g: &CsrGraph,
    gamma: f32,
    init: Option<&[u32]>,
    sweeps: &mut u32,
) -> (Vec<u32>, bool) {
    let n = g.n;
    if n == 0 || g.two_m <= 0.0 {
        return (vec![0; n], false);
    }
    let mut community_of: Vec<u32> = match init {
        Some(labels) => labels.to_vec(),
        None => (0..n as u32).collect(),
    };
    let initial = community_of.clone();
    let n_labels = (community_of.iter().max().copied().unwrap_or(0) as usize) + 1;
    let mut sum_tot = vec![0.0f32; n_labels.max(n)];
    for v in 0..n {
        sum_tot[community_of[v] as usize] += g.degree[v];
    }

    loop {
        if *sweeps >= MAX_SWEEPS {
            break;
        }
        *sweeps += 1;
        let mut moved_this_sweep = false;
        for v in 0..n {
            let kv = g.degree[v];
            let c_old = community_of[v];
            // Detach v from its community.
            sum_tot[c_old as usize] -= kv;
            community_of[v] = u32::MAX;
            // Accumulate k_{v,C} per neighboring community.
            let mut cand: Vec<(u32, f32)> = Vec::new();
            for idx in g.adj_ptr[v]..g.adj_ptr[v + 1] {
                let to = g.adj_to[idx];
                if to == v {
                    continue;
                }
                let w = g.adj_w[idx];
                let c = community_of[to];
                match cand.iter_mut().find(|(label, _)| *label == c) {
                    Some(entry) => entry.1 += w,
                    None => cand.push((c, w)),
                }
            }
            cand.sort_by_key(|&(label, _)| label);
            // Argmax gain; strict > keeps smallest label on ties and
            // requires a positive gain to move.
            let mut best_label: Option<u32> = None;
            let mut best_gain = 0.0f32;
            for &(label, kw) in &cand {
                let gain = kw - gamma * sum_tot[label as usize] * kv / g.two_m;
                if gain > best_gain {
                    best_gain = gain;
                    best_label = Some(label);
                }
            }
            let target = best_label.unwrap_or(c_old);
            community_of[v] = target;
            sum_tot[target as usize] += kv;
            if target != c_old {
                moved_this_sweep = true;
            }
        }
        if !moved_this_sweep {
            break;
        }
    }

    let moved = community_of.iter().zip(initial.iter()).any(|(a, b)| a != b);
    (renumber_by_min_member(&community_of), moved)
}

/// Aggregate `g` by partition `part` (labels 0..k): one super-node per
/// community, internal weight becomes the super-node self-loop,
/// cross-community weights are summed between super-node pairs.
fn aggregate(g: &CsrGraph, part: &[u32]) -> CsrGraph {
    let k = (part.iter().max().copied().unwrap_or(0) as usize) + 1;
    let mut self_loop = vec![0.0f32; k];
    for v in 0..g.n {
        self_loop[part[v] as usize] += g.self_loop[v];
    }
    let mut cross: Vec<(usize, usize, f32)> = Vec::new();
    for v in 0..g.n {
        for idx in g.adj_ptr[v]..g.adj_ptr[v + 1] {
            let to = g.adj_to[idx];
            if to <= v {
                continue; // each undirected pair once
            }
            let (cv, ct) = (part[v] as usize, part[to] as usize);
            let w = g.adj_w[idx];
            if cv == ct {
                self_loop[cv] += w;
            } else if cv < ct {
                cross.push((cv, ct, w));
            } else {
                cross.push((ct, cv, w));
            }
        }
    }
    cross.sort_by_key(|&(a, b, _)| (a, b));
    let mut merged: Vec<(usize, usize, f32)> = Vec::with_capacity(cross.len());
    for (a, b, w) in cross {
        match merged.last_mut() {
            Some((la, lb, lw)) if *la == a && *lb == b => *lw += w,
            _ => merged.push((a, b, w)),
        }
    }
    csr_from_pairs(k, &merged, &self_loop)
}

/// Louvain over one connected component's subgraph: alternate local
/// moving and aggregation until a level makes no moves. Returns labels
/// renumbered by smallest member (component-local indices).
fn louvain_component(g0: &CsrGraph, gamma: f32, sweeps: &mut u32) -> Vec<u32> {
    let n = g0.n;
    if n <= 1 {
        return vec![0; n];
    }
    let mut cur = g0.clone();
    // Original node -> current-level node (community label of last level).
    let mut mapping: Vec<u32> = (0..n as u32).collect();
    loop {
        let (part, moved) = local_moving(&cur, gamma, None, sweeps);
        for m in mapping.iter_mut() {
            *m = part[*m as usize];
        }
        if !moved {
            break;
        }
        let k = (part.iter().max().copied().unwrap_or(0) as usize) + 1;
        if k >= cur.n || *sweeps >= MAX_SWEEPS {
            break;
        }
        cur = aggregate(&cur, &part);
    }
    renumber_by_min_member(&mapping)
}

/// Extract the induced subgraph over `members` (global indices,
/// ascending) with dense local indices 0..members.len().
fn subgraph(g: &CsrGraph, members: &[usize]) -> CsrGraph {
    let mut local_of = vec![usize::MAX; g.n];
    for (local, &glob) in members.iter().enumerate() {
        local_of[glob] = local;
    }
    let mut pairs: Vec<(usize, usize, f32)> = Vec::new();
    for (local, &glob) in members.iter().enumerate() {
        for idx in g.adj_ptr[glob]..g.adj_ptr[glob + 1] {
            let to_g = g.adj_to[idx];
            let to_l = local_of[to_g];
            if to_l != usize::MAX && to_l > local {
                pairs.push((local, to_l, g.adj_w[idx]));
            }
        }
    }
    pairs.sort_by_key(|&(a, b, _)| (a, b));
    csr_from_pairs(members.len(), &pairs, &vec![0.0; members.len()])
}

/// Run detection over `entities` (any order — indices are positional)
/// with directed `edges`. See module docs for the algorithm.
pub fn detect(entities: &[EntityRef], edges: &[DirectedEdgeInput], resolution: f32) -> Detection {
    let n = entities.len();
    let gamma = if resolution.is_finite() && resolution > 0.0 {
        resolution
    } else {
        1.0
    };
    let graph = build_csr(n, edges);
    let mut assignment = vec![0u32; n];
    let mut sweeps = 0u32;

    // BFS components over positive-degree nodes, ascending order.
    let mut visited = vec![false; n];
    // Community 0 is reserved for isolated entities; functional
    // community ids start at 1 and are contiguous across components.
    let mut offset = 1u32;
    for start in 0..n {
        if visited[start] || graph.degree_of(start) <= 0.0 {
            continue;
        }
        let mut members: Vec<usize> = Vec::new();
        let mut stack = vec![start];
        visited[start] = true;
        while let Some(v) = stack.pop() {
            members.push(v);
            for idx in graph.adj_ptr[v]..graph.adj_ptr[v + 1] {
                let to = graph.adj_to[idx];
                if !visited[to] {
                    visited[to] = true;
                    stack.push(to);
                }
            }
        }
        members.sort_unstable();
        let sub = subgraph(&graph, &members);
        let labels = louvain_component(&sub, gamma, &mut sweeps);
        let local_count = labels.iter().max().copied().unwrap_or(0) + 1;
        for (local, &glob) in members.iter().enumerate() {
            assignment[glob] = offset + labels[local];
        }
        offset += local_count;
    }

    // Modularity + internal/external weights from the final partition.
    let max_id = assignment.iter().max().copied().unwrap_or(0);
    let n_comm = (max_id as usize) + 1;
    let mut internal = vec![0.0f32; n_comm];
    let mut external = vec![0.0f32; n_comm];
    let mut degree_sum = vec![0.0f32; n_comm];
    for v in 0..n {
        degree_sum[assignment[v] as usize] += graph.degree_of(v);
    }
    for v in 0..n {
        for idx in graph.adj_ptr[v]..graph.adj_ptr[v + 1] {
            let to = graph.adj_to[idx];
            if to <= v {
                continue;
            }
            let (cv, ct) = (assignment[v] as usize, assignment[to] as usize);
            let w = graph.adj_w[idx];
            if cv == ct {
                internal[cv] += w;
            } else {
                external[cv] += w;
                external[ct] += w;
            }
        }
    }
    let two_m = graph.two_m;
    let modularity = |c: usize| -> f32 {
        if two_m <= 0.0 {
            0.0
        } else {
            internal[c] / (two_m / 2.0) - (degree_sum[c] / two_m).powi(2)
        }
    };
    let mut total_q = 0.0f32;
    let mut communities: Vec<CommunityInfo> = Vec::with_capacity(n_comm);
    for c in 0..n_comm {
        let contrib = modularity(c);
        total_q += contrib;
        communities.push(CommunityInfo {
            community_id: c as u32,
            members: Vec::new(),
            internal_weight: internal[c],
            external_weight: external[c],
            modularity_contribution: contrib,
        });
    }
    for v in 0..n {
        communities[assignment[v] as usize].members.push(v);
    }

    Detection {
        assignment,
        modularity: total_q,
        sweeps,
        communities,
    }
}

/// Named, DB-ready view of one community (guide table columns subset).
#[derive(Debug, Clone)]
pub struct NamedCommunity {
    pub community_id: u32,
    pub name: String,
    /// Global entity indices, ascending.
    pub members: Vec<usize>,
    pub entity_count: u32,
    pub hub_index: Option<usize>,
    pub hub_entity_id: Option<String>,
    /// Simple (last-segment) name of the hub's qualified name.
    pub hub_entity_name: Option<String>,
    pub modularity_contribution: f32,
    pub internal_edge_weight: f32,
    pub external_edge_weight: f32,
    pub dominant_language: Option<String>,
}

/// Split a qualified name into path segments on `::` and `.`.
fn qname_segments(qname: &str) -> Vec<String> {
    qname
        .replace("::", ".")
        .split('.')
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect()
}

/// Last segment of a qualified name (the simple name); falls back to
/// the whole string when it has no separator.
fn simple_name(qname: &str) -> String {
    match qname_segments(qname).last() {
        Some(seg) => seg.to_string(),
        None => qname.to_string(),
    }
}

/// Modal language over members; ties → lexicographically smallest.
fn dominant_language(entities: &[EntityRef], members: &[usize]) -> Option<String> {
    let mut counts: HashMap<&str, usize> = HashMap::new();
    for &i in members {
        *counts.entry(entities[i].language.as_str()).or_insert(0) += 1;
    }
    counts
        .into_iter()
        .min_by(|(lang_a, count_a), (lang_b, count_b)| {
            count_b.cmp(count_a).then_with(|| lang_a.cmp(lang_b))
        })
        .map(|(lang, _)| lang.to_string())
}

/// Hub of a community: member with max weighted in-degree from
/// intra-community directed edges (multiplier-applied). Ties broken by
/// shortest qualified_name, then smallest entity_id.
fn find_hub(
    entities: &[EntityRef],
    edges: &[DirectedEdgeInput],
    members: &[usize],
    assignment: &[u32],
    community_id: u32,
) -> Option<usize> {
    let mut in_weight: HashMap<usize, f32> = HashMap::new();
    for e in edges {
        if e.from == e.to
            || e.from >= entities.len()
            || e.to >= entities.len()
            || assignment[e.to] != community_id
            || assignment[e.from] != community_id
        {
            continue;
        }
        let w = e.weight * edge_multiplier(&e.edge_type);
        if w.is_finite() && w > 0.0 {
            *in_weight.entry(e.to).or_insert(0.0) += w;
        }
    }
    members.iter().copied().min_by(|&a, &b| {
        let wa = in_weight.get(&a).copied().unwrap_or(0.0);
        let wb = in_weight.get(&b).copied().unwrap_or(0.0);
        wb.partial_cmp(&wa)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| {
                entities[a]
                    .qualified_name
                    .chars()
                    .count()
                    .cmp(&entities[b].qualified_name.chars().count())
            })
            .then_with(|| entities[a].entity_id.cmp(&entities[b].entity_id))
    })
}

/// Base (pre-collision) name for one functional community.
fn base_name(entities: &[EntityRef], members: &[usize], hub: usize) -> String {
    if members.len() == 1 {
        return simple_name(&entities[members[0]].qualified_name);
    }
    let total = members.len();
    let member_segments: Vec<Vec<String>> = members
        .iter()
        .map(|&i| qname_segments(&entities[i].qualified_name))
        .collect();
    let kept: Vec<String> = qname_segments(&entities[hub].qualified_name)
        .into_iter()
        .filter(|seg| {
            let present = member_segments
                .iter()
                .filter(|segs| segs.contains(seg))
                .count();
            present * 2 >= total
        })
        .collect();
    if kept.is_empty() {
        simple_name(&entities[hub].qualified_name)
    } else {
        kept.join("-")
    }
}

/// Assign names + hub/stats to every community in `det`. Membership is
/// taken from `det.assignment`; internal/external weights and Q
/// contributions come from `det.communities`. Community 0 is always
/// named "isolated" and never gets a hub. Name collisions among
/// functional communities get `-{community_id}` appended to every
/// collider.
pub fn name_communities(
    entities: &[EntityRef],
    edges: &[DirectedEdgeInput],
    det: &Detection,
) -> Vec<NamedCommunity> {
    let max_id = det.assignment.iter().max().copied().unwrap_or(0);
    let mut members_by_id: Vec<Vec<usize>> = vec![Vec::new(); (max_id as usize) + 1];
    for (idx, &c) in det.assignment.iter().enumerate() {
        members_by_id[c as usize].push(idx);
    }

    let mut named: Vec<NamedCommunity> = Vec::with_capacity(members_by_id.len());
    for (cid, members) in members_by_id.iter().enumerate() {
        let community_id = cid as u32;
        let info = det.communities.get(cid);
        let (hub_index, name) = if community_id == 0 {
            (None, "isolated".to_string())
        } else {
            let hub = find_hub(entities, edges, members, &det.assignment, community_id);
            let name = match hub {
                Some(h) => base_name(entities, members, h),
                None => "unnamed".to_string(),
            };
            (hub, name)
        };
        named.push(NamedCommunity {
            community_id,
            name,
            members: members.clone(),
            entity_count: members.len() as u32,
            hub_index,
            hub_entity_id: hub_index.map(|h| entities[h].entity_id.clone()),
            hub_entity_name: hub_index.map(|h| simple_name(&entities[h].qualified_name)),
            modularity_contribution: info.map_or(0.0, |i| i.modularity_contribution),
            internal_edge_weight: info.map_or(0.0, |i| i.internal_weight),
            external_edge_weight: info.map_or(0.0, |i| i.external_weight),
            dominant_language: dominant_language(entities, members),
        });
    }

    // Collision suffixes: count names across ALL communities (so a
    // functional community literally named "isolated" is suffixed),
    // but never rename community 0 itself.
    let mut counts: HashMap<String, usize> = HashMap::new();
    for nc in &named {
        *counts.entry(nc.name.clone()).or_insert(0) += 1;
    }
    for nc in &mut named {
        if nc.community_id != 0 && counts[&nc.name] > 1 {
            nc.name = format!("{}-{}", nc.name, nc.community_id);
        }
    }
    named
}

/// Community-detection persistence error.
#[derive(Debug)]
pub enum LouvainError {
    Db(rusqlite::Error),
}

impl std::fmt::Display for LouvainError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LouvainError::Db(e) => write!(f, "louvain db error: {e}"),
        }
    }
}

impl std::error::Error for LouvainError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            LouvainError::Db(e) => Some(e),
        }
    }
}

impl From<rusqlite::Error> for LouvainError {
    fn from(e: rusqlite::Error) -> Self {
        LouvainError::Db(e)
    }
}

/// Coordinator-facing summary of one detection run.
#[derive(Debug, Clone, PartialEq)]
pub struct CommunityStats {
    /// Functional communities found (excludes isolated id 0).
    pub communities: u32,
    pub isolated_entities: u32,
    pub modularity: f32,
    pub resolution: f32,
    pub sweeps: u32,
    pub duration_ms: u64,
    /// Edges skipped because an endpoint was missing from the entity
    /// map (defensive; writer cascades should prevent this).
    pub skipped_edges: u64,
}

/// Load entities + directed edges from SQLite, run detection, and
/// persist results in a single transaction: replace the `communities`
/// table and write every entity's `community_id` (including isolated
/// 0) via chunked IN-list updates.
pub fn run_detection(
    conn: &rusqlite::Connection,
    resolution: f32,
    git_commit: &str,
) -> Result<CommunityStats, LouvainError> {
    let started = std::time::Instant::now();
    let mut stmt = conn.prepare(
        "SELECT entity_id, qualified_name, language FROM code_entities ORDER BY entity_id",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(EntityRef {
            entity_id: r.get(0)?,
            qualified_name: r.get(1)?,
            language: r.get(2)?,
        })
    })?;
    let mut entities: Vec<EntityRef> = Vec::new();
    for row in rows {
        entities.push(row?);
    }
    drop(stmt);

    let index_of: HashMap<&str, usize> = entities
        .iter()
        .enumerate()
        .map(|(i, e)| (e.entity_id.as_str(), i))
        .collect();
    let mut edges: Vec<DirectedEdgeInput> = Vec::new();
    let mut skipped_edges = 0u64;
    let mut stmt = conn.prepare(
        "SELECT from_entity_id, to_entity_id, edge_type, weight FROM entity_edges \
         WHERE to_entity_id IS NOT NULL AND from_entity_id != to_entity_id",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, f64>(3)?,
        ))
    })?;
    for row in rows {
        let (from_id, to_id, edge_type, weight) = row?;
        match (index_of.get(from_id.as_str()), index_of.get(to_id.as_str())) {
            (Some(&from), Some(&to)) => edges.push(DirectedEdgeInput {
                from,
                to,
                edge_type,
                weight: weight as f32,
            }),
            _ => skipped_edges += 1,
        }
    }
    drop(stmt);

    let det = detect(&entities, &edges, resolution);
    let named = name_communities(&entities, &edges, &det);
    let detected_at = chrono::Utc::now().timestamp();

    let tx = conn.unchecked_transaction()?;
    tx.execute("DELETE FROM communities", [])?;
    {
        let mut ins = tx.prepare(
            "INSERT INTO communities (community_id, name, entity_count, hub_entity_id, \
             hub_entity_name, modularity_contribution, internal_edge_weight, \
             external_edge_weight, dominant_language, git_commit, detected_at) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
        )?;
        for nc in &named {
            ins.execute(rusqlite::params![
                nc.community_id as i64,
                nc.name,
                nc.entity_count as i64,
                nc.hub_entity_id,
                nc.hub_entity_name,
                nc.modularity_contribution as f64,
                nc.internal_edge_weight as f64,
                nc.external_edge_weight as f64,
                nc.dominant_language,
                git_commit,
                detected_at,
            ])?;
        }
    }
    // Chunked IN-list updates (999-parameter ceiling; 1 param reserved
    // for the community id so chunks hold at most 998 entity ids).
    for nc in &named {
        for chunk in nc.members.chunks(998) {
            if chunk.is_empty() {
                continue;
            }
            let placeholders: Vec<String> =
                (0..chunk.len()).map(|i| format!("?{}", i + 2)).collect();
            let sql = format!(
                "UPDATE code_entities SET community_id = ?1 WHERE entity_id IN ({})",
                placeholders.join(", ")
            );
            let params: Vec<rusqlite::types::Value> =
                std::iter::once(rusqlite::types::Value::Integer(nc.community_id as i64))
                    .chain(
                        chunk
                            .iter()
                            .map(|&i| rusqlite::types::Value::Text(entities[i].entity_id.clone())),
                    )
                    .collect();
            tx.execute(&sql, rusqlite::params_from_iter(params))?;
        }
    }
    tx.commit()?;

    let isolated = named.first().map_or(0, |c| c.entity_count);
    Ok(CommunityStats {
        communities: (named.len() as u32).saturating_sub(1),
        isolated_entities: isolated,
        modularity: det.modularity,
        resolution,
        sweeps: det.sweeps,
        duration_ms: started.elapsed().as_millis() as u64,
        skipped_edges,
    })
}

/// One row of the CLI "top communities" listing.
#[derive(Debug, Clone)]
pub struct TopCommunity {
    pub name: String,
    pub entity_count: i64,
    pub dominant_language: Option<String>,
    /// Qualified name of the hub entity (JOIN via hub_entity_id).
    pub hub_qualified_name: Option<String>,
}

/// Read-only view of the persisted detection state for `index status`.
#[derive(Debug, Clone)]
pub struct LouvainStatus {
    /// True when the communities table holds any row.
    pub detected: bool,
    /// Functional communities (ids > 0).
    pub functional: i64,
    /// Entities in the isolated pseudo-community (0).
    pub isolated: i64,
    /// Overall Q = Σ stored modularity contributions.
    pub modularity: f32,
    /// Largest functional communities by entity_count (max 5).
    pub top: Vec<TopCommunity>,
}

/// Qualitative band for a modularity value (guide bands).
pub fn modularity_band(q: f32) -> &'static str {
    if q > 0.7 {
        "very high"
    } else if q >= 0.3 {
        "good"
    } else if q >= 0.1 {
        "moderate"
    } else {
        "poor"
    }
}

/// Snapshot the persisted communities table (no detection is run).
pub fn status_snapshot(conn: &rusqlite::Connection) -> Result<LouvainStatus, LouvainError> {
    let (functional, isolated, modularity): (i64, i64, f64) = conn.query_row(
        "SELECT \
             (SELECT COUNT(*) FROM communities WHERE community_id > 0), \
             (SELECT COALESCE(MAX(entity_count), 0) FROM communities WHERE community_id = 0), \
             (SELECT COALESCE(SUM(modularity_contribution), 0.0) FROM communities)",
        [],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    let total: i64 = conn.query_row("SELECT COUNT(*) FROM communities", [], |r| r.get(0))?;
    let mut stmt = conn.prepare(
        "SELECT c.name, c.entity_count, c.dominant_language, e.qualified_name \
         FROM communities c \
         LEFT JOIN code_entities e ON e.entity_id = c.hub_entity_id \
         WHERE c.community_id > 0 \
         ORDER BY c.entity_count DESC, c.community_id ASC \
         LIMIT 5",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(TopCommunity {
            name: r.get(0)?,
            entity_count: r.get(1)?,
            dominant_language: r.get(2)?,
            hub_qualified_name: r.get(3)?,
        })
    })?;
    let mut top = Vec::new();
    for row in rows {
        top.push(row?);
    }
    Ok(LouvainStatus {
        detected: total > 0,
        functional,
        isolated,
        modularity: modularity as f32,
        top,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ents(names: &[&str]) -> Vec<EntityRef> {
        names
            .iter()
            .map(|name| EntityRef {
                entity_id: name.to_string(),
                qualified_name: name.to_string(),
                language: "rust".to_string(),
            })
            .collect()
    }

    fn edge(from: usize, to: usize, ty: &str, w: f32) -> DirectedEdgeInput {
        DirectedEdgeInput {
            from,
            to,
            edge_type: ty.to_string(),
            weight: w,
        }
    }

    /// Guide-1 fixture: triangles {0,1,2} (w 3.0 after ×1.5) and
    /// {3,4,5,6} (w 2.25) joined by a weak bridge 0–3 (0.05 after ×0.5).
    fn two_clusters() -> (Vec<EntityRef>, Vec<DirectedEdgeInput>) {
        let entities = ents(&[
            "a::a1", "a::a2", "a::a3", "p::p1", "p::p2", "p::p3", "p::p4",
        ]);
        let mut edges = Vec::new();
        for &(u, v) in &[(0, 1), (0, 2), (1, 2)] {
            edges.push(edge(u, v, "Calls", 2.0));
        }
        for &(u, v) in &[(3, 4), (3, 5), (3, 6), (4, 5), (4, 6), (5, 6)] {
            edges.push(edge(u, v, "Calls", 1.5));
        }
        edges.push(edge(0, 3, "Imports", 0.1));
        (entities, edges)
    }

    /// Guide 1: two clusters + weak bridge → two communities, Q > 0.3.
    #[test]
    fn guide1_two_clusters_split_with_weak_bridge() {
        let (entities, edges) = two_clusters();
        let det = detect(&entities, &edges, 1.0);
        assert_eq!(det.assignment.len(), 7);
        let c1 = det.assignment[0];
        assert_ne!(c1, 0);
        assert_eq!(det.assignment[1], c1);
        assert_eq!(det.assignment[2], c1);
        let c2 = det.assignment[3];
        assert_ne!(c2, 0);
        assert_ne!(c2, c1);
        for v in 4..7 {
            assert_eq!(det.assignment[v], c2);
        }
        assert!(det.modularity > 0.3, "Q = {}", det.modularity);
    }

    /// Guide 3: two disjoint cliques get unique global ids.
    #[test]
    fn guide3_two_cliques_unique_global_ids() {
        let entities = ents(&["x::a", "x::b", "x::c", "y::a", "y::b", "y::c"]);
        let mut edges = Vec::new();
        for &(u, v) in &[(0, 1), (0, 2), (1, 2), (3, 4), (3, 5), (4, 5)] {
            edges.push(edge(u, v, "Calls", 1.0));
        }
        let det = detect(&entities, &edges, 1.0);
        assert_eq!(det.assignment[0], det.assignment[1]);
        assert_eq!(det.assignment[1], det.assignment[2]);
        assert_eq!(det.assignment[3], det.assignment[4]);
        assert_eq!(det.assignment[4], det.assignment[5]);
        assert_ne!(det.assignment[0], det.assignment[3]);
        assert_ne!(det.assignment[0], 0);
        assert_ne!(det.assignment[3], 0);
    }

    /// Guide 4: directed pairs sum into one undirected weight;
    /// self-loops are filtered by the builder.
    #[test]
    fn guide4_directed_sum_and_self_loop_filter() {
        // Unknown type "Custom" has multiplier 1.0.
        let edges = vec![
            edge(0, 1, "Custom", 1.0),
            edge(1, 0, "Custom", 2.0),
            edge(0, 0, "Custom", 5.0), // self-loop: must be ignored
        ];
        let g = build_csr(2, &edges);
        assert_eq!(g.degree_of(0), 3.0);
        assert_eq!(g.degree_of(1), 3.0);
        assert_eq!(g.two_m, 6.0);

        let one_way = build_csr(2, &[edge(0, 1, "Custom", 1.5)]);
        assert_eq!(one_way.degree_of(0), 1.5);
        assert_eq!(one_way.degree_of(1), 1.5);
    }

    /// Guide 5: identical inputs → identical assignment and Q.
    #[test]
    fn guide5_deterministic_repeated_runs() {
        let (entities, edges) = two_clusters();
        let a = detect(&entities, &edges, 1.0);
        let b = detect(&entities, &edges, 1.0);
        assert_eq!(a.assignment, b.assignment);
        assert_eq!(a.modularity, b.modularity);
        assert_eq!(a.sweeps, b.sweeps);
    }

    /// Guide 10: Q bounds — structured graphs score high, a complete
    /// graph scores ≈ 0, two cliques + bridge score > 0.4.
    #[test]
    fn guide10_modularity_bounds() {
        let (entities, edges) = two_clusters();
        let structured = detect(&entities, &edges, 1.0);
        assert!(structured.modularity > 0.3, "Q = {}", structured.modularity);

        // Complete graph K5, equal weights → one community, Q ≈ 0.
        let k5 = ents(&["k::a", "k::b", "k::c", "k::d", "k::e"]);
        let mut k5_edges = Vec::new();
        for u in 0..5 {
            for v in (u + 1)..5 {
                k5_edges.push(edge(u, v, "Calls", 1.0));
            }
        }
        let complete = detect(&k5, &k5_edges, 1.0);
        assert!(
            complete
                .assignment
                .iter()
                .all(|&c| c == complete.assignment[0]),
            "complete graph must form a single community"
        );
        assert!(
            complete.modularity.abs() < 0.05,
            "Q = {}",
            complete.modularity
        );

        // Two K4 cliques + weak bridge.
        let mut names: Vec<String> = (0..4).map(|i| format!("l::e{i}")).collect();
        names.extend((0..4).map(|i| format!("r::e{i}")));
        let refs: Vec<&str> = names.iter().map(String::as_str).collect();
        let cliques = ents(&refs);
        let mut cedges = Vec::new();
        for base in [0usize, 4] {
            for u in base..base + 4 {
                for v in (u + 1)..base + 4 {
                    cedges.push(edge(u, v, "Calls", 2.0));
                }
            }
        }
        cedges.push(edge(0, 4, "Imports", 0.2));
        let det = detect(&cliques, &cedges, 1.0);
        assert!(det.modularity > 0.4, "Q = {}", det.modularity);
        assert_ne!(det.assignment[0], det.assignment[4]);
    }

    /// Guide 15: sweeps stay well under the cap, and the final partition
    /// is a fixed point of local moving (verification sweep: no moves).
    #[test]
    fn guide15_sweep_cap_and_fixed_point() {
        let (entities, edges) = two_clusters();
        let det = detect(&entities, &edges, 1.0);
        assert!(det.sweeps >= 1, "expected at least one sweep");
        assert!(det.sweeps < 100, "sweeps = {}", det.sweeps);

        let g = build_csr(entities.len(), &edges);
        let mut extra = 0u32;
        let (part, moved) = local_moving(&g, 1.0, Some(&det.assignment), &mut extra);
        assert!(!moved, "final partition must be a local-moving fixed point");
        // Renumbered verification partition matches detection labels
        // (detection labels are already min-member ordered).
        let detect_renumbered = renumber_by_min_member(&det.assignment);
        assert_eq!(part, detect_renumbered);
    }

    /// Build a stub Detection with a fixed partition for naming tests
    /// (naming is a pure function of entities + partition + edges).
    fn stub_detection(assignment: Vec<u32>) -> Detection {
        let n_comm = (assignment.iter().max().copied().unwrap_or(0) as usize) + 1;
        Detection {
            assignment,
            modularity: 0.0,
            sweeps: 0,
            communities: (0..n_comm as u32)
                .map(|community_id| CommunityInfo {
                    community_id,
                    members: Vec::new(),
                    internal_weight: 1.0,
                    external_weight: 0.5,
                    modularity_contribution: 0.1,
                })
                .collect(),
        }
    }

    /// Guide 8: ≥50% hub segments form the name; a single-entity
    /// community takes the entity's simple name.
    #[test]
    fn guide8_naming_majority_segments_and_single_entity() {
        // Community 1: auth 4/4, token 3/4 (75%) → "auth-token".
        // Community 2: single entity → "charge".
        let mut entities = ents(&[
            "auth::token::validate",
            "auth::token::refresh",
            "auth::token::issue",
            "auth::session",
            "payment::processor::charge",
        ]);
        entities[3].language = "python".to_string(); // 3 rust vs 1 python
        let edges = vec![
            edge(1, 0, "Calls", 2.0),
            edge(2, 0, "Calls", 2.0),
            edge(3, 0, "Calls", 2.0),
        ];
        let det = stub_detection(vec![1, 1, 1, 1, 2]);
        let named = name_communities(&entities, &edges, &det);
        assert_eq!(named[0].name, "isolated");
        assert_eq!(named[1].name, "auth-token");
        assert_eq!(named[1].entity_count, 4);
        assert_eq!(named[1].hub_entity_name.as_deref(), Some("validate"));
        assert_eq!(named[1].dominant_language.as_deref(), Some("rust"));
        assert_eq!(named[2].name, "charge");
        assert_eq!(named[2].entity_count, 1);
        assert_eq!(named[2].hub_entity_name.as_deref(), Some("charge"));
    }

    /// Guide 9: identical base names are suffixed on every collider.
    #[test]
    fn guide9_naming_collisions_suffixed() {
        let entities = ents(&[
            "auth::login",
            "auth::logout",
            "auth::session",
            "auth::register",
            "auth::token",
            "auth::verify",
        ]);
        let edges = vec![
            edge(1, 0, "Calls", 2.0),
            edge(2, 0, "Calls", 2.0),
            edge(4, 3, "Calls", 2.0),
            edge(5, 3, "Calls", 2.0),
        ];
        let det = stub_detection(vec![1, 1, 1, 2, 2, 2]);
        let named = name_communities(&entities, &edges, &det);
        assert_eq!(named[1].name, "auth-1");
        assert_eq!(named[2].name, "auth-2");
        assert_ne!(named[1].name, "auth");
        assert_ne!(named[2].name, "auth");
    }

    /// Hub tie-breaks (shortest qname, then smallest id) and dominant
    /// language tie-break (lexicographically smallest).
    #[test]
    fn hub_and_language_tie_breaks() {
        let mut entities = ents(&["mod::longername", "mod::zz"]);
        entities[0].language = "rust".to_string();
        entities[1].language = "python".to_string(); // 1-1 tie → "python"
                                                     // Equal in-weight into both members.
        let edges = vec![edge(0, 1, "Calls", 1.0), edge(1, 0, "Calls", 1.0)];
        let det = stub_detection(vec![1, 1]);
        let named = name_communities(&entities, &edges, &det);
        assert_eq!(named[1].hub_index, Some(1), "shorter qname wins the tie");
        assert_eq!(named[1].hub_entity_name.as_deref(), Some("zz"));
        assert_eq!(named[1].dominant_language.as_deref(), Some("python"));
    }
}
