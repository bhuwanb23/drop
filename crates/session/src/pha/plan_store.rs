//! Plan persistence, DFPEP seeding helper, and EXECUTE checkpoint
//! snapshots (sub-phase 3.1). Extracted from `loop.rs` to keep the
//! main loop file within the project's size budget.

use agent_core::types::{TaskPlanFull, CURRENT_PLAN_SCHEMA_VERSION};
use rusqlite::Connection;

use super::runners::dfpep_seed_json;
use super::state::PhaseStateMachine;
use super::transitions::db_err;
use super::SessionLoopParams;

fn to_json_string<T: serde::Serialize>(value: &T) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "[]".to_string())
}

/// Persist a built plan into `task_plans` (sub-phase 3.5: full
/// TaskPlanFull JSON + the PLAN-A constraint document column).
pub(super) fn store_plan(
    conn: &Connection,
    state: &PhaseStateMachine,
    full: &TaskPlanFull,
) -> Result<(), agent_core::types::AgentError> {
    let constraint_document = full
        .constraint_document
        .as_ref()
        .map(|doc| serde_json::to_string(doc).unwrap_or_else(|_| "null".to_string()));
    conn.execute(
        "INSERT INTO task_plans (plan_id, session_id, complexity, token_budget, \
         nodes, edges, parallel_groups, critical_path, multi_agent_viable, \
         estimated_turns, schema_version, constraint_document, created_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
        rusqlite::params![
            uuid::Uuid::new_v4().to_string(),
            state.session_id.to_string(),
            format!("{:?}", full.complexity),
            i64::from(full.token_budget),
            to_json_string(&full.nodes),
            to_json_string(&full.edges),
            to_json_string(&full.parallel_groups),
            to_json_string(&full.critical_path),
            i64::from(u8::from(full.multi_agent_viable)),
            i64::from(full.estimated_turns),
            i64::from(CURRENT_PLAN_SCHEMA_VERSION),
            constraint_document,
            chrono::Utc::now().timestamp(),
        ],
    )
    .map_err(db_err)?;
    Ok(())
}

/// DFPEP seed JSON for the PLAN phase (guide-sanctioned: failure or
/// no targets proceeds without DFPEP).
pub(super) fn compute_dfpep(
    state: &PhaseStateMachine,
    conn: &Connection,
    params: &SessionLoopParams,
) -> Option<String> {
    let targets = state
        .orient_state
        .task_plan
        .as_ref()
        .map(|plan| plan.target_entities.clone())
        .unwrap_or_default();
    dfpep_seed_json(conn, &targets, &params.dfpep_config)
}
