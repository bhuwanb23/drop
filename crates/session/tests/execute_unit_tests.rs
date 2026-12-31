#![allow(clippy::unwrap_used, clippy::panic, clippy::expect_used)]
//! Sub-phase 3.6 EXECUTE unit tests: T7 result attribution +
//! detector criteria, T13 hints rendering, T15 cyclic-group hints.
//! (Loop-level cyclic completion is unreachable through the
//! structured PLAN path — wrapper validation rejects cyclic topo
//! orders — so T15 is pinned at hint/detect level here.)

mod common;

use agent_core::types::{
    BudgetState, ChangeType, NodeId, Phase, PlanEdgeType, TaskComplexity, TaskPlan, TaskPlanFull,
    TestRunResult, ValidatedEditPlan, ValidatedTDGEdge, ValidatedTDGNode,
};
use common::tool_fixture::{entity_pair, first_entity, fixture, INDEXED_FILES};
use common::*;
use session::pha::context::BudgetPin;
use session::pha::detect::{attribute, current_group, node_satisfied};
use session::pha::hints::build_execute_hints;
use session::pha::tdg::build_tdg;
use session::pha::PhaseStateMachine;

fn dummy_task_plan(session: agent_core::types::SessionId) -> TaskPlan {
    TaskPlan {
        plan_id: uuid::Uuid::new_v4(),
        session_id: session,
        created_at: chrono::Utc::now(),
        raw_task: "unit".to_string(),
        target_entities: Vec::new(),
        dependency_entities: Vec::new(),
        test_entities: Vec::new(),
        risk_flags: Vec::new(),
        estimated_complexity: TaskComplexity::Simple,
        has_database_changes: false,
        has_concurrent_code: false,
        has_ui_changes: false,
        ambiguities: Vec::new(),
        extraction_strategy: Default::default(),
    }
}

fn vnode(id: u32, qualified: &str, tests: &[&str]) -> ValidatedTDGNode {
    ValidatedTDGNode {
        node_id: id,
        entity_name: qualified
            .rsplit("::")
            .next()
            .unwrap_or(qualified)
            .to_string(),
        qualified_name: qualified.to_string(),
        file_path: "src/lib.rs".to_string(),
        change_type: ChangeType::Fix,
        change_description: format!("Change {qualified} for the unit test"),
        covering_tests: tests.iter().map(|t| t.to_string()).collect(),
        estimated_complexity_score: 2,
        community_id: 0,
        is_database_entity: false,
        is_test_entity: false,
        must_edit: true,
    }
}

fn vedge(from: u32, to: u32) -> ValidatedTDGEdge {
    ValidatedTDGEdge {
        from_node: from,
        to_node: to,
        edge_type: PlanEdgeType::DependsOn,
        reason: "unit test edge".to_string(),
    }
}

fn make_plan(
    nodes: Vec<ValidatedTDGNode>,
    edges: Vec<ValidatedTDGEdge>,
    groups: Vec<Vec<u32>>,
    topo: Vec<u32>,
) -> ValidatedEditPlan {
    let budget = session::pha::tdg::budget_for_complexity(
        TaskComplexity::Simple,
        &agent_core::config::BudgetConfig::default(),
    );
    ValidatedEditPlan::new(
        nodes,
        edges,
        groups,
        topo,
        TaskComplexity::Simple,
        budget,
        false,
        3,
    )
}

fn build_with(fx: &common::tool_fixture::Fixture, validated: &ValidatedEditPlan) -> TaskPlanFull {
    let conn = fx.services.conn.lock().unwrap();
    build_tdg(
        &conn,
        validated,
        dummy_task_plan(fx.session_id),
        None,
        None,
        1.0,
        &agent_core::config::BudgetConfig::default(),
    )
}

fn state_with(fx: &common::tool_fixture::Fixture, full: TaskPlanFull) -> PhaseStateMachine {
    let config = test_config();
    let assignment = test_assignment();
    let mut state = PhaseStateMachine::new(
        fx.session_id,
        "execute units".to_string(),
        &config.phases,
        &assignment,
        fx.tracer.clone(),
    );
    state.current_phase = Phase::Execute;
    state.plan_state.task_plan_full = Some(full);
    state
}

fn pin() -> BudgetPin {
    BudgetPin {
        state: BudgetState::Nominal,
        pct_used: 0,
    }
}

fn pass_result(targets: &[&str]) -> TestRunResult {
    TestRunResult {
        targets: targets.iter().map(|t| t.to_string()).collect(),
        pass_count: 1,
        fail_count: 0,
        skip_count: 0,
        results: Vec::new(),
        captured_turn: 1,
    }
}

/// T7 — run_tests attribution goes to the maximally-overlapping
/// node (empty targets → current), and the detector requires
/// edit + post-edit passing result for THAT node only.
#[test]
fn t7_attribution_and_detector() {
    let fx = fixture("u7", true, &INDEXED_FILES);
    let (alpha, _alpha_test) = {
        let conn = fx.services.conn.lock().unwrap();
        entity_pair(&conn, "alpha")
    };
    let beta = {
        let conn = fx.services.conn.lock().unwrap();
        first_entity(&conn, "beta")
    };
    let validated = make_plan(
        vec![
            vnode(0, &alpha, &["alpha_is_one"]),
            vnode(1, &beta, &["beta_is_two"]),
        ],
        vec![vedge(1, 0)],
        vec![vec![0], vec![1]],
        vec![0, 1],
    );
    let full = build_with(&fx, &validated);

    assert_eq!(
        attribute(&["alpha_is_one".to_string()], &full, Some(NodeId(1))),
        Some(NodeId(0)),
        "other node's tests attribute to that node"
    );
    assert_eq!(
        attribute(&["beta_is_two".to_string()], &full, Some(NodeId(0))),
        Some(NodeId(1))
    );
    assert_eq!(
        attribute(&[], &full, Some(NodeId(1))),
        Some(NodeId(1)),
        "empty targets attribute to the current node"
    );
    assert_eq!(
        attribute(&["unrelated".to_string()], &full, Some(NodeId(0))),
        None
    );

    let node0 = full
        .nodes
        .iter()
        .find(|n| n.node_id == NodeId(0))
        .unwrap()
        .clone();
    let node1 = full
        .nodes
        .iter()
        .find(|n| n.node_id == NodeId(1))
        .unwrap()
        .clone();
    let mut state = state_with(&fx, full);
    let exec = &mut state.execute_state;
    exec.session_edited_files.push("src/lib.rs".to_string());
    exec.test_after_edit.insert(NodeId(0));
    exec.last_test_results
        .insert(NodeId(0), pass_result(&["alpha_is_one"]));
    assert!(
        node_satisfied(&node0, exec),
        "edit + post-edit pass satisfies"
    );
    assert!(
        !node_satisfied(&node1, exec),
        "node1 has no result of its own — not satisfied by node0's"
    );

    exec.test_after_edit.remove(&NodeId(0));
    assert!(
        !node_satisfied(&node0, exec),
        "result captured before the last edit does not count"
    );

    exec.test_after_edit.insert(NodeId(0));
    exec.last_test_results
        .get_mut(&NodeId(0))
        .unwrap()
        .fail_count = 1;
    assert!(
        !node_satisfied(&node0, exec),
        "failing result never satisfies"
    );
    fx.cleanup();
}

/// T13 — hints at node index 2 with two completed: completed lines
/// carry checkmarks + pass counts, remaining is `(none)`, current
/// is the third node, first turn on it.
#[test]
fn t13_hints_completed_remaining_first_turn() {
    let fx = fixture("u13", true, &INDEXED_FILES);
    let conn = fx.services.conn.lock().unwrap();
    let alpha = entity_pair(&conn, "alpha").0;
    let beta = first_entity(&conn, "beta");
    let greet = first_entity(&conn, "greet");
    drop(conn);
    let validated = make_plan(
        vec![
            vnode(0, &alpha, &["alpha_is_one"]),
            vnode(1, &beta, &[]),
            vnode(2, &greet, &[]),
        ],
        vec![vedge(1, 0), vedge(2, 1)],
        vec![vec![0], vec![1], vec![2]],
        vec![0, 1, 2],
    );
    let full = build_with(&fx, &validated);
    let mut state = state_with(&fx, full);
    state.execute_state.current_node_index = 2;
    state.execute_state.completed_node_ids.insert(NodeId(0));
    state.execute_state.completed_node_ids.insert(NodeId(1));
    state
        .execute_state
        .last_test_results
        .insert(NodeId(0), pass_result(&["alpha_is_one"]));

    let conn = fx.services.conn.lock().unwrap();
    let hints = build_execute_hints(&state, Some(&conn), &pin(), &[]);
    drop(conn);

    assert_eq!(hints.current_node_index, 2);
    assert_eq!(hints.nodes_total, 3);
    assert!(
        hints.entity.contains("greet"),
        "current is third node: {}",
        hints.entity
    );
    assert!(
        hints.completed_lines.contains(&alpha),
        "completed has alpha: {}",
        hints.completed_lines
    );
    assert!(
        hints.completed_lines.contains("1 tests passing"),
        "pass count rendered: {}",
        hints.completed_lines
    );
    assert!(hints.completed_lines.contains(&beta), "completed has beta");
    assert!(
        hints.remaining_lines.contains("(none)"),
        "nothing remains: {}",
        hints.remaining_lines
    );
    assert!(hints.is_node_first_turn, "no attempts recorded yet");
    fx.cleanup();
}

/// T15 — cyclic group [[0,1]]: hints list both nodes with the
/// edited-together instruction, and detect groups them atomically.
#[test]
fn t15_cyclic_hints_and_group() {
    let fx = fixture("u15", true, &INDEXED_FILES);
    let conn = fx.services.conn.lock().unwrap();
    let alpha = entity_pair(&conn, "alpha").0;
    let beta = first_entity(&conn, "beta");
    drop(conn);
    let validated = make_plan(
        vec![vnode(0, &alpha, &[]), vnode(1, &beta, &[])],
        vec![vedge(0, 1), vedge(1, 0)],
        vec![vec![0, 1]],
        vec![0, 1],
    );
    let full = build_with(&fx, &validated);
    let group = current_group(&full, NodeId(0));
    assert!(
        group.contains(&NodeId(0)) && group.contains(&NodeId(1)) && group.len() == 2,
        "cyclic group contains both nodes: {group:?}"
    );

    let mut state = state_with(&fx, full);
    state.execute_state.current_node_index = 0;
    let conn = fx.services.conn.lock().unwrap();
    let hints = build_execute_hints(&state, Some(&conn), &pin(), &[]);
    drop(conn);
    assert!(
        hints.cyclic_note.contains(&alpha),
        "note lists alpha: {}",
        hints.cyclic_note
    );
    assert!(
        hints.cyclic_note.contains(&beta),
        "note lists beta: {}",
        hints.cyclic_note
    );
    assert!(
        hints.cyclic_note.contains("edited together"),
        "note carries the group instruction: {}",
        hints.cyclic_note
    );
    fx.cleanup();
}
