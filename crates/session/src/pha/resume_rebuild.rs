//! Reconstruction helpers for the resume loader (sub-phase
//! 3.8): task-plan rebuilding from task_plans columns, blob
//! restores for orient state, turn-counter seeding, and trace
//! scans shared with the loader in `resume.rs`.

use agent_core::types::{
    ConstraintDocument, NodeId, Phase, SessionId, TaskComplexity, TaskPlan, TaskPlanFull,
    ValidationResult,
};
use rusqlite::Connection;
use serde_json::Value;

use super::resume::{parse_complexity, parse_phase, SessionRow};
use super::state::{EntitySummary, PhaseStateMachine, PlanStep};

pub(super) fn blob(conn: &Connection, session_id: &SessionId, key: &str) -> Option<String> {
    conn.query_row(
        "SELECT state_value FROM session_state WHERE session_id = ?1 AND state_key = ?2",
        rusqlite::params![session_id.to_string(), key],
        |row| row.get(0),
    )
    .ok()
    .flatten()
}

pub(super) fn find_key<'a>(value: &'a Value, key: &str) -> Option<&'a Value> {
    match value {
        Value::Object(map) => map
            .get(key)
            .or_else(|| map.values().find_map(|v| find_key(v, key))),
        Value::Array(items) => items.iter().find_map(|v| find_key(v, key)),
        _ => None,
    }
}

pub(super) fn build_task_plan(
    conn: &Connection,
    session_id: &SessionId,
    row: &SessionRow,
    nodes: &[agent_core::types::TDGNode],
) -> TaskPlan {
    let (plan_id, created_at): (String, i64) = conn
        .query_row(
            "SELECT plan_id, created_at FROM task_plans \
             WHERE session_id = ?1 ORDER BY rowid DESC LIMIT 1",
            rusqlite::params![session_id.to_string()],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap_or_else(|_| (uuid::Uuid::new_v4().to_string(), 0));
    let mut test_entities: Vec<String> = Vec::new();
    for node in nodes {
        for test in &node.covering_tests {
            if !test_entities.contains(test) {
                test_entities.push(test.clone());
            }
        }
    }
    TaskPlan {
        plan_id: uuid::Uuid::parse_str(&plan_id).unwrap_or_else(|_| uuid::Uuid::new_v4()),
        session_id: *session_id,
        created_at: chrono::DateTime::from_timestamp(created_at, 0)
            .unwrap_or_else(chrono::Utc::now),
        raw_task: row.task_description.clone(),
        target_entities: nodes.iter().map(|n| n.qualified_name.clone()).collect(),
        dependency_entities: Vec::new(),
        test_entities,
        risk_flags: Vec::new(),
        estimated_complexity: row
            .complexity
            .as_deref()
            .map_or(TaskComplexity::Simple, parse_complexity),
        has_database_changes: false,
        has_concurrent_code: false,
        has_ui_changes: false,
        ambiguities: Vec::new(),
        extraction_strategy: Default::default(),
    }
}

/// task_plans row as loaded for plan reconstruction:
/// (complexity, token_budget, nodes, edges, parallel_groups,
/// multi_agent_viable, estimated_turns, critical_path,
/// constraint_document, checkpoint).
type LoadedPlanRow = (
    String,
    i64,
    String,
    String,
    String,
    i64,
    Option<i64>,
    String,
    Option<String>,
    Option<String>,
);

pub(super) fn load_task_plan_full(
    conn: &Connection,
    session_id: &SessionId,
    row: &SessionRow,
) -> Option<TaskPlanFull> {
    let loaded: Option<LoadedPlanRow> = conn
        .query_row(
            "SELECT complexity, token_budget, nodes, edges, parallel_groups, \
             multi_agent_viable, estimated_turns, critical_path, constraint_document, checkpoint \
             FROM task_plans WHERE session_id = ?1 ORDER BY rowid DESC LIMIT 1",
            rusqlite::params![session_id.to_string()],
            |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                    r.get(6)?,
                    r.get(7)?,
                    r.get(8)?,
                    r.get(9)?,
                ))
            },
        )
        .ok();
    let (
        complexity_s,
        token_budget,
        nodes_s,
        edges_s,
        groups_s,
        multi,
        est_turns,
        crit_s,
        doc_s,
        checkpoint_s,
    ) = loaded?;
    let nodes: Vec<agent_core::types::TDGNode> = serde_json::from_str(&nodes_s).ok()?;
    let edges: Vec<agent_core::types::TDGEdge> = serde_json::from_str(&edges_s).ok()?;
    let groups: Vec<Vec<NodeId>> = serde_json::from_str(&groups_s).unwrap_or_default();
    let critical: Vec<NodeId> = serde_json::from_str(&crit_s).unwrap_or_default();
    let constraint_document: Option<ConstraintDocument> =
        doc_s.as_deref().and_then(|s| serde_json::from_str(s).ok());
    let task_plan = build_task_plan(conn, session_id, row, &nodes);
    // Topological order: checkpoint payload wins; else flatten
    // the (topo-ordered) parallel groups, appending stragglers.
    let checkpoint: Value = checkpoint_s
        .as_deref()
        .and_then(|s| serde_json::from_str(s).ok())
        .unwrap_or(Value::Null);
    let payload_topo: Vec<NodeId> = checkpoint
        .get("topological_order")
        .and_then(Value::as_array)
        .map_or_else(Vec::new, |a| {
            a.iter()
                .filter_map(|v| v.as_u64().map(|n| NodeId(u32::try_from(n).unwrap_or(0))))
                .collect()
        });
    let mut topo: Vec<NodeId> = payload_topo
        .into_iter()
        .filter(|id| nodes.iter().any(|n| n.node_id == *id))
        .collect();
    for group in &groups {
        for id in group {
            if nodes.iter().any(|n| n.node_id == *id) && !topo.contains(id) {
                topo.push(*id);
            }
        }
    }
    for node in &nodes {
        if !topo.contains(&node.node_id) {
            topo.push(node.node_id);
        }
    }
    let cyclic_groups: Vec<Vec<NodeId>> = checkpoint
        .get("cyclic_groups")
        .and_then(Value::as_array)
        .filter(|a| !a.is_empty())
        .map_or_else(
            || groups.iter().filter(|g| g.len() > 1).cloned().collect(),
            |a| {
                a.iter()
                    .filter_map(|g| g.as_array())
                    .map(|g| {
                        g.iter()
                            .filter_map(|v| {
                                v.as_u64().map(|n| NodeId(u32::try_from(n).unwrap_or(0)))
                            })
                            .collect()
                    })
                    .collect()
            },
        );
    Some(TaskPlanFull {
        task_plan,
        nodes,
        edges,
        parallel_groups: groups,
        critical_path: critical,
        topological_order: topo,
        multi_agent_viable: multi != 0,
        complexity: parse_complexity(&complexity_s),
        token_budget: u32::try_from(token_budget.max(0)).unwrap_or(0),
        cyclic_groups,
        community_span: 0,
        knowledge_graph_missing_nodes: Vec::new(),
        constraint_document,
        validation_result: None::<ValidationResult>,
        plan_quality_score: 0.0,
        estimated_turns: est_turns.map_or(0, |n| u32::try_from(n.max(0)).unwrap_or(0)),
    })
}

pub(super) fn seed_turn_counters(
    conn: &Connection,
    session_id: &SessionId,
    state: &mut PhaseStateMachine,
) {
    let Ok(mut stmt) = conn.prepare(
        "SELECT phase, COUNT(*) FROM action_trace \
         WHERE session_id = ?1 AND action_type = 'TURN_STARTED' GROUP BY phase",
    ) else {
        return;
    };
    let Ok(rows) = stmt.query_map(rusqlite::params![session_id.to_string()], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
    }) else {
        return;
    };
    for row in rows.flatten() {
        let Some(phase) = parse_phase(&row.0) else {
            continue;
        };
        let count = u8::try_from(row.1.max(0)).unwrap_or(u8::MAX);
        match phase {
            Phase::Orient => state.turn_counters.orient_turns = count,
            Phase::Plan => state.turn_counters.plan_turns = count,
            Phase::Execute => state.turn_counters.execute_turns = count,
            Phase::Verify => state.turn_counters.verify_turns = count,
        }
    }
}

pub(super) fn restore_orient(state: &mut PhaseStateMachine, blob_text: &str) {
    let Ok(value) = serde_json::from_str::<Value>(blob_text) else {
        return;
    };
    if let Some(entities) = value.get("found_entities").and_then(Value::as_array) {
        state.orient_state.found_entities = entities
            .iter()
            .filter_map(|e| {
                Some(EntitySummary {
                    qualified_name: e.get("qualified_name")?.as_str()?.to_string(),
                    file_path: e
                        .get("file_path")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string(),
                    entity_type: e
                        .get("entity_type")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string(),
                    signature: e
                        .get("signature")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string(),
                })
            })
            .collect();
    }
    if let Some(edges) = value.get("explored_edges").and_then(Value::as_array) {
        state.orient_state.explored_edges = edges
            .iter()
            .filter_map(|e| {
                let arr = e.as_array()?;
                Some((
                    arr.first()?.as_str()?.to_string(),
                    arr.get(1)?.as_str()?.to_string(),
                    arr.get(2)?.as_str()?.to_string(),
                ))
            })
            .collect();
    }
    if let Some(sigs) = value.get("file_signatures").and_then(Value::as_object) {
        state.orient_state.file_signatures = sigs
            .iter()
            .filter_map(|(p, h)| Some((std::path::PathBuf::from(p), h.as_str()?.to_string())))
            .collect();
    }
    for (key, target) in [("schema_tables_seen", 0), ("search_queries_made", 1)] {
        if let Some(arr) = value.get(key).and_then(Value::as_array) {
            let items: Vec<String> = arr
                .iter()
                .filter_map(|v| v.as_str().map(str::to_string))
                .collect();
            match target {
                0 => state.orient_state.schema_tables_seen = items,
                _ => state.orient_state.search_queries_made = items,
            }
        }
    }
    if let Some(n) = value.get("total_tool_calls").and_then(Value::as_u64) {
        state.orient_state.total_tool_calls = u32::try_from(n).unwrap_or(u32::MAX);
    }
    if let Some(n) = value.get("violation_count").and_then(Value::as_u64) {
        state.orient_state.violation_count = u32::try_from(n).unwrap_or(u32::MAX);
    }
}

/// Is `blob`'s plan_step string a known step?
pub(super) fn parse_plan_step(text: &str) -> Option<PlanStep> {
    match text {
        "Combined" => Some(PlanStep::Combined),
        "A" => Some(PlanStep::A),
        "B" => Some(PlanStep::B),
        "C" => Some(PlanStep::C),
        "Done" => Some(PlanStep::Done),
        _ => None,
    }
}
