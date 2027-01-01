//! EXECUTE node context injector (sub-phase 3.6): builds the
//! per-turn `ExecuteContextHints` the assembler renders into the
//! EXECUTE task context — current node focus, signature, test
//! status, budget note, completed/remaining summaries, and the
//! cyclic-group / edit-failure / rejection emphasis lines.

use rusqlite::Connection;

use agent_core::types::{BudgetState, ChangeType, NodeId};

use super::context::BudgetPin;
use super::sim::types::ContextModification;
use super::state::PhaseStateMachine;

/// Pre-rendered EXECUTE task-context lines for one turn.
#[derive(Debug, Clone, Default)]
pub struct ExecuteContextHints {
    /// 0-based index into topological order.
    pub current_node_index: usize,
    pub nodes_total: usize,
    pub entity: String,
    pub file: String,
    pub change: String,
    pub tests: String,
    pub signature_line: String,
    pub test_status_lines: String,
    pub budget_note: String,
    pub edit_failure_line: String,
    pub rejection_line: String,
    pub cyclic_note: String,
    pub create_file_note: String,
    pub completed_lines: String,
    pub remaining_lines: String,
    /// First turn spent on the current node.
    pub is_node_first_turn: bool,
    /// SIM correction-hint lines (4.1), rendered via `{SIM_NOTE}`.
    pub sim_note: String,
    /// SIM plan-anchor summary (4.1), prepended to the task context.
    pub sim_anchor: Option<String>,
}

#[derive(Clone)]
struct NodeView {
    id: u32,
    qualified: String,
    file: String,
    change: String,
    is_feature: bool,
    missing: bool,
    tests: Vec<String>,
}

fn node_views(state: &PhaseStateMachine) -> (Vec<NodeView>, Vec<u32>) {
    if let Some(full) = &state.plan_state.task_plan_full {
        let views = full
            .nodes
            .iter()
            .map(|n| NodeView {
                id: n.node_id.0,
                qualified: n.qualified_name.clone(),
                file: n.file_path.display().to_string(),
                change: format!("{:?}", n.change_type),
                is_feature: n.change_type == ChangeType::Feature,
                missing: n.knowledge_graph_missing,
                tests: n.covering_tests.clone(),
            })
            .collect();
        let topo = full.topological_order.iter().map(|id| id.0).collect();
        return (views, topo);
    }
    if let Some(plan) = &state.plan_state.validated_edit_plan {
        let views = plan
            .nodes
            .iter()
            .map(|n| NodeView {
                id: n.node_id,
                qualified: n.qualified_name.clone(),
                file: n.file_path.clone(),
                change: format!("{:?}", n.change_type),
                is_feature: n.change_type == ChangeType::Feature,
                missing: false,
                tests: n.covering_tests.clone(),
            })
            .collect();
        return (views, plan.topological_order.clone());
    }
    (Vec::new(), Vec::new())
}

fn entity_signature(conn: Option<&Connection>, qualified: &str) -> Option<String> {
    let conn = conn?;
    let signature: String = conn
        .query_row(
            "SELECT signature FROM code_entities \
             WHERE qualified_name = ?1 OR name = ?1 \
             ORDER BY qualified_name LIMIT 1",
            rusqlite::params![qualified],
            |row| row.get(0),
        )
        .ok()?;
    let trimmed = signature.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(
            trimmed
                .chars()
                .take(240)
                .collect::<String>()
                .replace('\n', " "),
        )
    }
}

fn test_status_lines(state: &PhaseStateMachine, current_id: Option<NodeId>) -> String {
    let Some(result) = current_id.and_then(|id| state.execute_state.last_test_results.get(&id))
    else {
        return String::new();
    };
    let total = result.pass_count + result.fail_count;
    let mut lines = vec![format!(
        "Last test run: {}/{total} passing",
        result.pass_count
    )];
    for outcome in result.results.iter().filter(|o| !o.passed).take(5) {
        let detail: String = outcome
            .detail
            .lines()
            .next()
            .unwrap_or("")
            .chars()
            .take(160)
            .collect();
        if detail.is_empty() {
            lines.push(format!("  ✗ {}", outcome.name));
        } else {
            lines.push(format!("  ✗ {}: {detail}", outcome.name));
        }
    }
    lines.join("\n")
}

/// One-screen plan summary injected by a SIM `InjectPlanAnchor` (4.1).
fn plan_anchor(views: &[NodeView], topo: &[u32]) -> String {
    let mut out = format!("PLAN ANCHOR — {} nodes in execution order:", topo.len());
    for (i, id) in topo.iter().enumerate() {
        if let Some(view) = views.iter().find(|v| v.id == *id) {
            out.push_str(&format!(
                "\n  {}. {} ({}) in {}",
                i + 1,
                view.qualified,
                view.change,
                view.file
            ));
        }
    }
    out
}

/// Build the hints for the upcoming EXECUTE turn. `sim_mods` are this
/// turn's SIM context modifications (4.1): `ForceNodeContext` overrides
/// the current-node selection, `InjectCorrectionHint` lines land in
/// `sim_note`, `InjectPlanAnchor` fills `sim_anchor`, and
/// `SetIsNodeFirstTurn` overrides the computed first-turn flag.
/// `TrimHistory` is applied by the loop before assembly, not here.
pub fn build_execute_hints(
    state: &PhaseStateMachine,
    conn: Option<&Connection>,
    pin: &BudgetPin,
    sim_mods: &[ContextModification],
) -> ExecuteContextHints {
    let (views, topo) = node_views(state);
    let mut index = state.execute_state.current_node_index;
    let mut sim_note = String::new();
    let mut sim_anchor: Option<String> = None;
    for m in sim_mods {
        match m {
            ContextModification::ForceNodeContext(id) => {
                if let Some(pos) = topo.iter().position(|t| *t == id.0) {
                    index = pos;
                }
            }
            ContextModification::InjectCorrectionHint(s) => {
                if !sim_note.is_empty() {
                    sim_note.push('\n');
                }
                sim_note.push_str(s);
            }
            ContextModification::InjectPlanAnchor => {
                sim_anchor = Some(plan_anchor(&views, &topo));
            }
            ContextModification::SetIsNodeFirstTurn(_) | ContextModification::TrimHistory(_) => {}
            // 4.4: applied by the loop to the model call, not assembly.
            ContextModification::EscalateModelTier(_) => {}
        }
    }
    let current_id_raw = topo.get(index).copied();
    let current = current_id_raw.and_then(|id| views.iter().find(|v| v.id == id));
    let current_id = current_id_raw.map(NodeId);
    let find = |id: u32| views.iter().find(|v| v.id == id);

    let mut completed_lines = Vec::new();
    let mut remaining_lines = Vec::new();
    for (pos, id) in topo.iter().enumerate() {
        let Some(view) = find(*id) else { continue };
        if state
            .execute_state
            .completed_node_ids
            .contains(&NodeId(*id))
        {
            let pass = state
                .execute_state
                .last_test_results
                .get(&NodeId(*id))
                .map_or(0, |r| r.pass_count);
            if state
                .execute_state
                .last_test_results
                .contains_key(&NodeId(*id))
            {
                completed_lines.push(format!(
                    "✓ {} ({}) — {pass} tests passing",
                    view.qualified, view.change
                ));
            } else {
                completed_lines.push(format!("✓ {} ({})", view.qualified, view.change));
            }
        } else if pos > index {
            remaining_lines.push(format!("→ {} ({})", view.qualified, view.change));
        }
    }

    let budget_note = match pin.state {
        BudgetState::Warning => format!(
            "Budget WARNING ({}% consumed): focus on completing the current node only.",
            pin.pct_used
        ),
        BudgetState::Critical => format!(
            "Budget CRITICAL ({}% consumed): complete the current node and call task_complete.",
            pin.pct_used
        ),
        _ => String::new(),
    };

    let cyclic_note = match (&state.plan_state.task_plan_full, current_id) {
        (Some(full), Some(cid)) => full
            .cyclic_groups
            .iter()
            .find(|g| g.contains(&cid) && g.len() > 1)
            .map_or_else(String::new, |group| {
                let mut note = String::from(
                    "Circular dependency detected. The following nodes must be edited together:",
                );
                for id in group {
                    if let Some(view) = find(id.0) {
                        note.push_str(&format!("\n  Node {}: {}", id.0, view.qualified));
                    }
                }
                note.push_str("\nEdit all of them before running tests.");
                note
            }),
        _ => String::new(),
    };

    let create_file_note = match current {
        Some(view) if view.missing || view.is_feature => {
            "Note: target entity/file may not exist yet — use create_file if needed.".to_string()
        }
        _ => String::new(),
    };

    let mut is_node_first_turn = match current_id {
        Some(cid) => state
            .execute_state
            .node_attempts
            .get(&cid)
            .is_none_or(|&n| n == 0),
        None => true,
    };
    for m in sim_mods {
        if let ContextModification::SetIsNodeFirstTurn(b) = m {
            is_node_first_turn = *b;
        }
    }

    ExecuteContextHints {
        current_node_index: index,
        nodes_total: topo.len(),
        entity: current.map_or_else(|| "(none)".to_string(), |v| v.qualified.clone()),
        file: current.map_or_else(|| "-".to_string(), |v| v.file.clone()),
        change: current.map_or_else(|| "-".to_string(), |v| v.change.clone()),
        tests: match current {
            Some(view) if !view.tests.is_empty() => view.tests.join(", "),
            Some(_) => "(none listed)".to_string(),
            None => "(none listed)".to_string(),
        },
        signature_line: match current {
            Some(view) => entity_signature(conn, &view.qualified)
                .map_or_else(String::new, |s| format!("Current signature: {s}")),
            None => String::new(),
        },
        test_status_lines: test_status_lines(state, current_id),
        budget_note,
        edit_failure_line: state.execute_state.last_edit_failure.as_ref().map_or_else(
            String::new,
            |failure| {
                format!(
                    "⚠ Last edit attempt FAILED — {failure}\n  \
                     Action required: Call get_entity or get_file to read the current content first."
                )
            },
        ),
        rejection_line: state
            .execute_state
            .last_task_complete_rejection
            .as_ref()
            .map_or_else(String::new, |criteria| {
                format!(
                    "⚠ task_complete was rejected — unmet: {}. Address these criteria, then call task_complete again.",
                    criteria.join(", ")
                )
            }),
        cyclic_note,
        create_file_note,
        completed_lines: if completed_lines.is_empty() {
            "(none)".to_string()
        } else {
            completed_lines.join("\n")
        },
        remaining_lines: if remaining_lines.is_empty() {
            "(none)".to_string()
        } else {
            remaining_lines.join("\n")
        },
        is_node_first_turn,
        sim_note,
        sim_anchor,
    }
}
