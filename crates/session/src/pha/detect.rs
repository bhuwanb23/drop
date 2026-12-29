//! EXECUTE completion detection helpers (sub-phase 3.6): pure
//! functions over `ExecutePhaseState` + `TaskPlanFull` deciding
//! when a TDG node is objectively complete (guide Criteria 1–2),
//! which node a `run_tests` result belongs to, and which nodes
//! form the current cyclic unit.

use agent_core::types::{NodeId, TDGNode, TaskPlanFull};

use super::state::ExecutePhaseState;

pub fn path_matches(a: &str, b: &str) -> bool {
    !a.is_empty() && !b.is_empty() && (a == b || a.ends_with(b) || b.ends_with(a))
}

/// Attribute a `run_tests` call to a node: the node whose covering
/// tests overlap `targets` most (empty targets → current node).
pub fn attribute(
    targets: &[String],
    plan: &TaskPlanFull,
    current: Option<NodeId>,
) -> Option<NodeId> {
    if targets.is_empty() {
        return current;
    }
    let mut best: Option<(NodeId, usize)> = None;
    for node in &plan.nodes {
        let score = node
            .covering_tests
            .iter()
            .filter(|covered| {
                targets
                    .iter()
                    .any(|t| *t == **covered || covered.ends_with(t.as_str()))
            })
            .count();
        if score > 0 && best.is_none_or(|(_, s)| score > s) {
            best = Some((node.node_id, score));
        }
    }
    best.map(|(id, _)| id)
}

/// The cyclic group containing `current` (all members worked as one
/// unit), or just the current node when it is acyclic.
pub fn current_group(plan: &TaskPlanFull, current: NodeId) -> Vec<NodeId> {
    for group in &plan.cyclic_groups {
        if group.contains(&current) {
            return group.clone();
        }
    }
    vec![current]
}

/// Guide Criteria 1–2 for one node: an edit matching the node's
/// file was applied this session, and (when covering tests exist)
/// the node's latest attributed test run passes and postdates its
/// last edit.
pub fn node_satisfied(node: &TDGNode, exec: &ExecutePhaseState) -> bool {
    let edited = exec
        .session_edited_files
        .iter()
        .any(|f| path_matches(f, &node.file_path.to_string_lossy()));
    if !edited {
        return false;
    }
    if node.covering_tests.is_empty() {
        return true;
    }
    if !exec.test_after_edit.contains(&node.node_id) {
        return false;
    }
    match exec.last_test_results.get(&node.node_id) {
        Some(r) => r.pass_count > 0 && r.fail_count == 0,
        None => false,
    }
}

/// Criterion names reported on `NodeCompletionDetected`.
pub fn criterion_names(node: &TDGNode) -> Vec<String> {
    let mut criteria = vec!["ENTITY_EDITED".to_string()];
    if !node.covering_tests.is_empty() {
        criteria.push("TESTS_PASS".to_string());
    }
    criteria
}
