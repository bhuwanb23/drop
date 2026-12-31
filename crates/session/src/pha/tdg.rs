//! TDG builder (sub-phase 3.5): turns the model's
//! `ValidatedEditPlan` into the storage `TaskPlanFull` through
//! five pure stages — graph augmentation, edge validation,
//! topological verification/cycle handling, parallel-group
//! verification, complexity/budget classification. No model
//! calls; the only I/O is `code_entities` lookups on `conn`.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::PathBuf;

use agent_core::config::BudgetConfig;
use agent_core::types::{
    ChangeType, ConstraintDocument, NodeId, PlanEdgeType, TDGEdge, TDGNode, TaskComplexity,
    TaskPlan, TaskPlanFull, ValidatedEditPlan, ValidationResult,
};
use rusqlite::Connection;

use super::tdg_topo::{critical_chain, verify_parallel_groups, verify_topology};

/// Token budget per complexity level, from `BudgetConfig` (guide
/// Stage-5 table defaults 15k/35k/75k; also the 2.5 cross-field
/// invariant). Sub-phase 3.10 fix: these buckets were hardcoded,
/// so user `[budget]` config had no effect on fresh runs.
pub fn budget_for_complexity(complexity: TaskComplexity, budget: &BudgetConfig) -> u32 {
    match complexity {
        TaskComplexity::Simple => budget.simple_task_tokens,
        TaskComplexity::Moderate => budget.moderate_task_tokens,
        TaskComplexity::Complex => budget.complex_task_tokens,
    }
}

/// Guide table: node count + community span → complexity.
fn classify(node_count: usize, community_span: u32) -> TaskComplexity {
    let span = community_span.max(1);
    if node_count >= 11 || span >= 3 {
        TaskComplexity::Complex
    } else if node_count <= 3 && span <= 1 {
        TaskComplexity::Simple
    } else {
        TaskComplexity::Moderate
    }
}

struct GraphRow {
    file_path: String,
    line_start: Option<u32>,
    line_end: Option<u32>,
    language: Option<String>,
    body_hash: Option<String>,
    community_id: Option<u32>,
    is_test: bool,
    is_public: bool,
}

fn lookup_entity(conn: &Connection, qualified_name: &str) -> Option<GraphRow> {
    conn.query_row(
        "SELECT file_path, line_start, line_end, language, body_hash, \
         community_id, is_test, is_public FROM code_entities \
         WHERE qualified_name = ?1 OR name = ?1 ORDER BY qualified_name LIMIT 1",
        rusqlite::params![qualified_name],
        |row| {
            Ok(GraphRow {
                file_path: row.get(0)?,
                line_start: row
                    .get::<_, i64>(1)
                    .ok()
                    .and_then(|v| u32::try_from(v).ok()),
                line_end: row
                    .get::<_, i64>(2)
                    .ok()
                    .and_then(|v| u32::try_from(v).ok()),
                language: row.get(3)?,
                body_hash: row.get(4)?,
                community_id: row
                    .get::<_, Option<i64>>(5)?
                    .and_then(|v| u32::try_from(v).ok()),
                is_test: row.get::<_, i64>(6)? != 0,
                is_public: row.get::<_, i64>(7)? != 0,
            })
        },
    )
    .ok()
}

/// Stage 1: build storage nodes, augmenting from the knowledge
/// graph (authoritative for is_test/community when present).
fn build_nodes(conn: &Connection, validated: &ValidatedEditPlan) -> (Vec<TDGNode>, Vec<NodeId>) {
    let mut nodes = Vec::with_capacity(validated.nodes.len());
    let mut missing = Vec::new();
    for node in &validated.nodes {
        let graph = lookup_entity(conn, &node.qualified_name);
        let (mut is_test_entity, mut community_id) = (node.is_test_entity, node.community_id);
        if let Some(row) = &graph {
            if row.is_test {
                is_test_entity = true;
            }
            if let Some(cid) = row.community_id {
                community_id = cid;
            }
        }
        let knowledge_graph_missing = graph.is_none();
        if knowledge_graph_missing {
            log::warn!(
                "PLAN TDG node {} ({}) not found in knowledge graph",
                node.node_id,
                node.qualified_name
            );
            missing.push(NodeId(node.node_id));
        }
        let file_path = if node.file_path.is_empty() {
            match &graph {
                Some(row) => PathBuf::from(&row.file_path),
                None => PathBuf::new(),
            }
        } else {
            PathBuf::from(&node.file_path)
        };
        nodes.push(TDGNode {
            node_id: NodeId(node.node_id),
            entity_name: node.entity_name.clone(),
            qualified_name: node.qualified_name.clone(),
            file_path,
            change_type: node.change_type,
            change_description: node.change_description.clone(),
            covering_tests: node.covering_tests.clone(),
            constraints: Vec::new(),
            community_id,
            estimated_complexity_score: node.estimated_complexity_score,
            is_database_entity: node.is_database_entity,
            is_test_entity,
            is_derived_entity: false,
            must_edit: node.must_edit,
            done: false,
            line_start: graph.as_ref().and_then(|row| row.line_start),
            line_end: graph.as_ref().and_then(|row| row.line_end),
            language: graph.as_ref().and_then(|row| row.language.clone()),
            body_hash: graph.as_ref().and_then(|row| row.body_hash.clone()),
            is_public: graph.as_ref().is_some_and(|row| row.is_public),
            knowledge_graph_missing,
        });
    }
    (nodes, missing)
}

struct KeptEdge {
    from: u32,
    to: u32,
    kind: PlanEdgeType,
    reason: String,
}

/// Stage 2: referential integrity, self-edge removal, semantic
/// warnings. Dangling/self edges are dropped; semantic mismatches
/// are warned about and retained.
fn build_edges(validated: &ValidatedEditPlan, nodes: &[TDGNode]) -> Vec<KeptEdge> {
    let valid_ids: HashSet<u32> = nodes.iter().map(|n| n.node_id.0).collect();
    let is_test: HashMap<u32, bool> = nodes
        .iter()
        .map(|n| (n.node_id.0, n.is_test_entity))
        .collect();
    let mut kept = Vec::new();
    for edge in &validated.edges {
        if edge.from_node == edge.to_node {
            log::warn!("PLAN TDG self-edge on node {} removed", edge.from_node);
            continue;
        }
        if !valid_ids.contains(&edge.from_node) || !valid_ids.contains(&edge.to_node) {
            log::warn!(
                "PLAN TDG edge {}->{} references unknown node; removed",
                edge.from_node,
                edge.to_node
            );
            continue;
        }
        if edge.edge_type == PlanEdgeType::DependsOn
            && is_test.get(&edge.from_node).copied().unwrap_or(false)
            && !is_test.get(&edge.to_node).copied().unwrap_or(false)
        {
            log::warn!(
                "PLAN TDG edge {}->{}: test node DependsOn non-test; Tests edge expected",
                edge.from_node,
                edge.to_node
            );
        }
        kept.push(KeptEdge {
            from: edge.from_node,
            to: edge.to_node,
            kind: edge.edge_type,
            reason: edge.reason.clone(),
        });
    }
    kept
}

/// DependsOn adjacency: `deps[from]` = nodes `from` waits for.
fn dependency_map(edges: &[KeptEdge]) -> HashMap<u32, Vec<u32>> {
    let mut deps: HashMap<u32, Vec<u32>> = HashMap::new();
    for edge in edges {
        if edge.kind == PlanEdgeType::DependsOn {
            deps.entry(edge.from).or_default().push(edge.to);
        }
    }
    deps
}

/// Build the storage plan from a validated model plan (the five
/// TDG-builder stages). `quality` is the structured-call quality
/// (0.0 when unknown, e.g. Simple combined fallback paths).
pub fn build_tdg(
    conn: &Connection,
    validated: &ValidatedEditPlan,
    task_plan: TaskPlan,
    constraints: Option<ConstraintDocument>,
    validation: Option<ValidationResult>,
    quality: f32,
    budget_config: &BudgetConfig,
) -> TaskPlanFull {
    let (nodes, missing) = build_nodes(conn, validated);
    let edges = build_edges(validated, &nodes);
    let all_ids: BTreeSet<u32> = nodes.iter().map(|n| n.node_id.0).collect();
    let deps = dependency_map(&edges);
    let (topo, cyclic_groups, drop_edges) =
        verify_topology(&validated.topological_order, &all_ids, &deps);
    let final_edges: Vec<KeptEdge> = edges
        .into_iter()
        .filter(|edge| {
            !(edge.kind == PlanEdgeType::DependsOn && drop_edges.contains(&(edge.from, edge.to)))
        })
        .collect();
    let final_deps = dependency_map(&final_edges);
    let parallel = verify_parallel_groups(&validated.parallel_groups, &all_ids, &final_deps, &topo);
    let critical_path = critical_chain(&topo, &final_deps);
    let community_span = u32::try_from(
        nodes
            .iter()
            .map(|n| n.community_id)
            .collect::<HashSet<_>>()
            .len(),
    )
    .unwrap_or(u32::MAX);
    let computed = classify(nodes.len(), community_span);
    if computed != validated.complexity {
        log::warn!(
            "PLAN TDG complexity override: model {:?} -> computed {:?} ({} nodes, span {})",
            validated.complexity,
            computed,
            nodes.len(),
            community_span
        );
    }
    TaskPlanFull {
        task_plan,
        nodes,
        edges: final_edges
            .iter()
            .map(|edge| TDGEdge {
                from_node: NodeId(edge.from),
                to_node: NodeId(edge.to),
                edge_type: edge.kind.into(),
                reason: edge.reason.clone(),
            })
            .collect(),
        parallel_groups: parallel
            .iter()
            .map(|group| group.iter().map(|id| NodeId(*id)).collect())
            .collect(),
        critical_path: critical_path.iter().map(|id| NodeId(*id)).collect(),
        topological_order: topo.iter().map(|id| NodeId(*id)).collect(),
        multi_agent_viable: parallel.len() >= 2,
        complexity: computed,
        token_budget: budget_for_complexity(computed, budget_config),
        cyclic_groups: cyclic_groups
            .iter()
            .map(|group| group.iter().map(|id| NodeId(*id)).collect())
            .collect(),
        community_span,
        knowledge_graph_missing_nodes: missing,
        constraint_document: constraints,
        validation_result: validation,
        plan_quality_score: quality,
        estimated_turns: validated.estimated_turns,
    }
}

/// Minimal plan from a TaskPlan (budget-exhaustion fallback):
/// one Fix node per target entity, input order, no edges.
pub fn minimal_plan(task_plan: &TaskPlan, budget_config: &BudgetConfig) -> ValidatedEditPlan {
    let targets: Vec<String> = if task_plan.target_entities.is_empty() {
        vec![task_plan.raw_task.clone()]
    } else {
        task_plan.target_entities.clone()
    };
    let nodes: Vec<agent_core::types::ValidatedTDGNode> = targets
        .iter()
        .enumerate()
        .map(|(index, qualified)| agent_core::types::ValidatedTDGNode {
            node_id: u32::try_from(index).unwrap_or(u32::MAX),
            entity_name: qualified
                .rsplit("::")
                .next()
                .unwrap_or(qualified.as_str())
                .to_string(),
            qualified_name: (*qualified).clone(),
            file_path: String::new(),
            change_type: ChangeType::Fix,
            change_description: format!("Edit {qualified} for the task (minimal plan)"),
            covering_tests: Vec::new(),
            estimated_complexity_score: 2,
            community_id: 0,
            is_database_entity: false,
            is_test_entity: qualified.contains("test"),
            must_edit: true,
        })
        .collect();
    let ids: Vec<u32> = nodes.iter().map(|node| node.node_id).collect();
    let turns = u32::try_from(ids.len().clamp(1, 20)).unwrap_or(1);
    ValidatedEditPlan::new(
        nodes,
        Vec::new(),
        vec![ids.clone()],
        ids,
        task_plan.estimated_complexity,
        budget_for_complexity(task_plan.estimated_complexity, budget_config),
        false,
        turns,
    )
}
