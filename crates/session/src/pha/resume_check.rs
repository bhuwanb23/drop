//! Consistency verifier for resume (sub-phase 3.8): checks the
//! world has not changed in ways that invalidate the persisted
//! plan — git branch/HEAD, plan-file hashes vs the session's
//! read_cache, completed-node validity (missing files revert),
//! and budget adequacy. Produces a `ConsistencyReport`; only a
//! branch change hard-blocks.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use agent_core::types::{BudgetTracker, NodeId, SessionId};
use rusqlite::Connection;

use super::state::PhaseStateMachine;

#[derive(Debug, Clone, Default)]
pub struct ConsistencyReport {
    pub git_note: Option<String>,
    /// (file, "completed" | "incomplete") for changed plan files.
    pub file_changes: Vec<(PathBuf, String)>,
    pub reverted_nodes: Vec<NodeId>,
    pub budget_note: Option<String>,
    pub block_resume: bool,
    pub warnings: Vec<String>,
    pub user_confirmation_required: bool,
}

fn git_state(project_root: &Path) -> Option<(Option<String>, Option<String>)> {
    let repo = git2::Repository::open(project_root).ok()?;
    let head = repo.head().ok()?;
    let branch = head.shorthand().map(str::to_string);
    let oid = head.target().map(|id| id.to_string());
    Some((branch, oid))
}

fn read_cache_hash(conn: &Connection, session_id: &SessionId, file: &str) -> Option<String> {
    let exact: Option<(String, String)> = conn
        .query_row(
            "SELECT content_hash, session_id FROM read_cache WHERE file_path = ?1",
            rusqlite::params![file],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .ok();
    if let Some((hash, owner)) = exact {
        if owner == session_id.to_string() {
            return Some(hash);
        }
        return None;
    }
    conn.query_row(
        "SELECT content_hash FROM read_cache \
         WHERE session_id = ?1 AND (file_path LIKE '%/' || ?2 OR file_path = ?2) \
         ORDER BY length(file_path) LIMIT 1",
        rusqlite::params![session_id.to_string(), file],
        |r| r.get(0),
    )
    .ok()
}

fn current_hash(project_root: &Path, file: &str) -> Option<String> {
    let text = std::fs::read_to_string(project_root.join(file)).ok()?;
    Some(knowledge::extract::body_hash(&text))
}

/// Run all four consistency checks against the reconstructed
/// state. Reverted completed nodes are removed from the state
/// in place (and `current_node_index` recomputed).
#[allow(clippy::too_many_arguments)]
pub fn verify_consistency(
    conn: &Connection,
    session_id: &SessionId,
    state: &mut PhaseStateMachine,
    budget: &BudgetTracker,
    budget_was_raised: bool,
    project_root: &Path,
    session_git_branch: Option<&str>,
    session_git_commit: Option<&str>,
) -> ConsistencyReport {
    let mut report = ConsistencyReport::default();

    // Check 1: git branch / HEAD.
    match git_state(project_root) {
        Some((branch, oid)) => {
            let orig_branch = session_git_branch.unwrap_or_default();
            let cur_branch = branch.as_deref().unwrap_or_default();
            if !orig_branch.is_empty() && !cur_branch.is_empty() && orig_branch != cur_branch {
                report.block_resume = true;
                report.git_note = Some(format!(
                    "git branch changed from '{orig_branch}' to '{cur_branch}'; \
                     the plan was designed for '{orig_branch}'. \
                     Check out '{orig_branch}' and retry."
                ));
            } else if let (Some(orig), Some(cur)) = (session_git_commit, oid.as_deref()) {
                if !orig.is_empty() && orig != cur {
                    report.git_note = Some(
                        "git HEAD moved since the session was created; \
                         plan files are hash-checked below."
                            .to_string(),
                    );
                    report
                        .warnings
                        .push(report.git_note.clone().unwrap_or_default());
                }
            }
        }
        None => {
            report.git_note = Some("not a git repository; skipping git checks".to_string());
        }
    }

    // Checks 2+3: plan files vs read_cache; completed validity.
    let plan_files: Vec<(NodeId, String, bool)> = state
        .plan_state
        .task_plan_full
        .as_ref()
        .map_or_else(Vec::new, |plan| {
            plan.nodes
                .iter()
                .map(|n| {
                    (
                        n.node_id,
                        n.file_path.to_string_lossy().into_owned(),
                        state.execute_state.completed_node_ids.contains(&n.node_id),
                    )
                })
                .collect()
        });
    let mut completed_files: HashSet<String> = HashSet::new();
    let mut incomplete_files: HashSet<String> = HashSet::new();
    for (node_id, file, completed) in &plan_files {
        let full = project_root.join(file);
        if *completed && !full.exists() {
            report.reverted_nodes.push(*node_id);
            continue;
        }
        if *completed {
            completed_files.insert(file.clone());
        } else {
            incomplete_files.insert(file.clone());
        }
    }
    let mut checked: HashSet<String> = HashSet::new();
    for file in completed_files.union(&incomplete_files) {
        if !checked.insert(file.clone()) {
            continue;
        }
        let Some(recorded) = read_cache_hash(conn, session_id, file) else {
            continue;
        };
        let changed = current_hash(project_root, file).is_none_or(|current| current != recorded);
        if !changed {
            continue;
        }
        if incomplete_files.contains(file) {
            report.user_confirmation_required = true;
            report
                .file_changes
                .push((PathBuf::from(file), "incomplete".to_string()));
        } else {
            report
                .file_changes
                .push((PathBuf::from(file), "completed".to_string()));
        }
    }
    for (path, kind) in &report.file_changes {
        if kind == "incomplete" {
            report.warnings.push(format!(
                "file changed since the session started and belongs to \
                 incomplete work: {} (the edit plan may be stale)",
                path.display()
            ));
        } else {
            report.warnings.push(format!(
                "file changed since the session: {} (already-completed work; \
                 changes may conflict)",
                path.display()
            ));
        }
    }
    for node_id in &report.reverted_nodes {
        state.execute_state.completed_node_ids.remove(node_id);
        let name = state
            .plan_state
            .task_plan_full
            .as_ref()
            .and_then(|plan| plan.nodes.iter().find(|n| n.node_id == *node_id))
            .map_or_else(
                || format!("node {}", node_id.0),
                |n| n.qualified_name.clone(),
            );
        report.warnings.push(format!(
            "Node {} ({name}) appears to have been reverted — it will be re-executed",
            node_id.0
        ));
    }
    if !report.reverted_nodes.is_empty() {
        state.execute_state.all_nodes_complete = false;
        if let Some(plan) = &state.plan_state.task_plan_full {
            state.execute_state.current_node_index = plan
                .topological_order
                .iter()
                .position(|id| !state.execute_state.completed_node_ids.contains(id))
                .unwrap_or(plan.topological_order.len());
        }
    }

    // Check 4: budget adequacy.
    let used = budget.tokens_used;
    let total = budget.task_budget.max(1);
    if used >= total {
        if budget_was_raised {
            report.budget_note = Some(format!(
                "budget raised to {total} tokens for this resume ({used} already used)"
            ));
        } else {
            report.block_resume = true;
            report.budget_note = Some(format!(
                "budget is exhausted ({used}/{total} tokens); increase the budget \
                 in config or pass --budget-override before resuming"
            ));
        }
    } else if used.saturating_mul(10) >= total.saturating_mul(9) {
        report.budget_note = Some(format!(
            "only {} tokens remaining ({used}/{total} used); the session may not \
             complete before exhaustion",
            total - used
        ));
    }

    report
}
