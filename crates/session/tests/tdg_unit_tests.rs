#![allow(clippy::unwrap_used, clippy::panic, clippy::expect_used)]
//! Sub-phase 3.5 TDG builder unit tests T6–T12 and T15 (EXECUTE
//! context) against the indexed fixture graph.

mod common;

use agent_core::types::{
    BudgetState, ChangeType, NodeId, Phase, PlanEdgeType, TaskComplexity, TaskPlan, TaskPlanFull,
    ValidatedEditPlan, ValidatedTDGEdge, ValidatedTDGNode,
};
use common::tool_fixture::{entity_pair, first_entity, fixture, INDEXED_FILES};
use common::*;
use rusqlite::Connection;
use session::pha::context::{assemble, BudgetPin};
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

fn vnode(id: u32, qualified: &str, community: u32, is_test: bool) -> ValidatedTDGNode {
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
        covering_tests: Vec::new(),
        estimated_complexity_score: 2,
        community_id: community,
        is_database_entity: false,
        is_test_entity: is_test,
        must_edit: true,
    }
}

fn vedge(from: u32, to: u32, kind: PlanEdgeType) -> ValidatedTDGEdge {
    ValidatedTDGEdge {
        from_node: from,
        to_node: to,
        edge_type: kind,
        reason: "unit test edge".to_string(),
    }
}

fn make_plan(
    nodes: Vec<ValidatedTDGNode>,
    edges: Vec<ValidatedTDGEdge>,
    groups: Vec<Vec<u32>>,
    topo: Vec<u32>,
    complexity: TaskComplexity,
) -> ValidatedEditPlan {
    let budget = session::pha::tdg::budget_for_complexity(
        complexity,
        &agent_core::config::BudgetConfig::default(),
    );
    ValidatedEditPlan::new(nodes, edges, groups, topo, complexity, budget, false, 3)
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

fn names(conn: &Connection) -> (String, String, String) {
    (
        entity_pair(conn, "alpha").0,
        first_entity(conn, "beta"),
        first_entity(conn, "greet"),
    )
}

/// T6 — Stage 1 augments nodes from the graph (lines/language
/// populated; is_test/community graph-authoritative).
#[test]
fn t6_graph_augmentation() {
    let fx = fixture("t6", true, &INDEXED_FILES);
    let (alpha, alpha_test) = {
        let conn = fx.services.conn.lock().unwrap();
        entity_pair(&conn, "alpha")
    };
    {
        let conn = fx.services.conn.lock().unwrap();
        conn.execute(
            "UPDATE code_entities SET community_id = 7 WHERE qualified_name = ?1",
            rusqlite::params![alpha],
        )
        .unwrap();
    }
    let validated = make_plan(
        vec![
            vnode(0, &alpha, 999, false),
            vnode(1, &alpha_test, 999, false),
        ],
        vec![],
        vec![vec![0, 1]],
        vec![0, 1],
        TaskComplexity::Simple,
    );
    let full = build_with(&fx, &validated);
    let node0 = &full.nodes[0];
    assert!(!node0.knowledge_graph_missing);
    assert!(node0.line_start.is_some(), "line_start from graph");
    assert!(node0.line_end.is_some(), "line_end from graph");
    assert!(node0.language.is_some(), "language from graph");
    assert_eq!(node0.community_id, 7, "graph community wins");
    assert!(full.nodes[1].is_test_entity, "graph is_test wins");
    fx.cleanup();
}

/// T7 — missing entity is flagged and retained; others unaffected.
#[test]
fn t7_missing_entity_flagged() {
    let fx = fixture("t7", true, &INDEXED_FILES);
    let (alpha, _) = {
        let conn = fx.services.conn.lock().unwrap();
        entity_pair(&conn, "alpha")
    };
    let validated = make_plan(
        vec![
            vnode(0, &alpha, 0, false),
            vnode(1, "auth::token::nonexistent_function", 0, false),
        ],
        vec![],
        vec![vec![0, 1]],
        vec![0, 1],
        TaskComplexity::Simple,
    );
    let full = build_with(&fx, &validated);
    assert_eq!(full.nodes.len(), 2);
    assert!(!full.nodes[0].knowledge_graph_missing);
    assert!(full.nodes[1].knowledge_graph_missing);
    assert_eq!(full.knowledge_graph_missing_nodes, vec![NodeId(1)]);
    fx.cleanup();
}

/// T8 — invalid model topological order is recomputed.
#[test]
fn t8_topo_recomputed() {
    let fx = fixture("t8", true, &INDEXED_FILES);
    let (alpha, beta, _) = {
        let conn = fx.services.conn.lock().unwrap();
        names(&conn)
    };
    let validated = make_plan(
        vec![vnode(0, &alpha, 0, false), vnode(1, &beta, 0, false)],
        vec![vedge(1, 0, PlanEdgeType::DependsOn)],
        vec![vec![0], vec![1]],
        vec![1, 0],
        TaskComplexity::Simple,
    );
    let full = build_with(&fx, &validated);
    assert_eq!(full.topological_order, vec![NodeId(0), NodeId(1)]);
    fx.cleanup();
}

/// T9 — DependsOn cycle lands in cyclic_groups; intra-cycle
/// edges are removed.
#[test]
fn t9_cycle_detected() {
    let fx = fixture("t9", true, &INDEXED_FILES);
    let (alpha, beta, _) = {
        let conn = fx.services.conn.lock().unwrap();
        names(&conn)
    };
    let validated = make_plan(
        vec![vnode(0, &alpha, 0, false), vnode(1, &beta, 0, false)],
        vec![
            vedge(0, 1, PlanEdgeType::DependsOn),
            vedge(1, 0, PlanEdgeType::DependsOn),
        ],
        vec![vec![0, 1]],
        vec![0, 1],
        TaskComplexity::Simple,
    );
    let full = build_with(&fx, &validated);
    assert_eq!(full.cyclic_groups, vec![vec![NodeId(0), NodeId(1)]]);
    assert!(
        full.edges
            .iter()
            .all(|e| e.edge_type != agent_core::types::EdgeType::Uses),
        "intra-cycle DependsOn (Uses-mapped) edges removed: {:?}",
        full.edges
    );
    fx.cleanup();
}

/// T10 — parallel group containing a DependsOn pair is split by
/// topological level; viability recomputed.
#[test]
fn t10_parallel_group_split() {
    let fx = fixture("t10", true, &INDEXED_FILES);
    let (alpha, beta, _) = {
        let conn = fx.services.conn.lock().unwrap();
        names(&conn)
    };
    let validated = make_plan(
        vec![vnode(0, &alpha, 0, false), vnode(1, &beta, 0, false)],
        vec![vedge(1, 0, PlanEdgeType::DependsOn)],
        vec![vec![0, 1]],
        vec![0, 1],
        TaskComplexity::Simple,
    );
    let full = build_with(&fx, &validated);
    assert_eq!(full.parallel_groups, vec![vec![NodeId(0)], vec![NodeId(1)]]);
    assert!(full.multi_agent_viable);
    fx.cleanup();
}

/// T11 — complexity override: model says Simple, 7 nodes across
/// 3 communities → Complex with 75,000 budget.
#[test]
fn t11_complexity_override() {
    let fx = fixture("t11", true, &INDEXED_FILES);
    let (alpha, beta, greet) = {
        let conn = fx.services.conn.lock().unwrap();
        names(&conn)
    };
    let mut nodes = vec![
        vnode(0, &alpha, 0, false),
        vnode(1, &beta, 1, false),
        vnode(2, &greet, 2, false),
    ];
    for i in 3..7u32 {
        nodes.push(vnode(i, &format!("synthetic::f{i}"), i % 3, false));
    }
    let ids: Vec<u32> = (0..7).collect();
    let validated = make_plan(
        nodes,
        vec![],
        vec![ids.clone()],
        ids,
        TaskComplexity::Simple,
    );
    let full = build_with(&fx, &validated);
    assert_eq!(full.complexity, TaskComplexity::Complex);
    assert_eq!(full.token_budget, 75_000);
    fx.cleanup();
}

/// T12 — budget table: Simple 15k / Moderate 35k / Complex 75k.
#[test]
fn t12_budget_table() {
    let fx = fixture("t12", true, &INDEXED_FILES);
    let (alpha, beta, greet) = {
        let conn = fx.services.conn.lock().unwrap();
        names(&conn)
    };
    let simple = make_plan(
        vec![vnode(0, &alpha, 0, false), vnode(1, &beta, 0, false)],
        vec![],
        vec![vec![0, 1]],
        vec![0, 1],
        TaskComplexity::Complex,
    );
    let full = build_with(&fx, &simple);
    assert_eq!(full.complexity, TaskComplexity::Simple);
    assert_eq!(full.token_budget, 15_000);

    let mut nodes: Vec<ValidatedTDGNode> = vec![
        vnode(0, &alpha, 0, false),
        vnode(1, &beta, 1, false),
        vnode(2, &greet, 0, false),
    ];
    for i in 3..5u32 {
        nodes.push(vnode(i, &format!("synthetic::g{i}"), 1, false));
    }
    let ids: Vec<u32> = (0..5).collect();
    let moderate = make_plan(
        nodes,
        vec![],
        vec![ids.clone()],
        ids,
        TaskComplexity::Simple,
    );
    let full = build_with(&fx, &moderate);
    assert_eq!(full.complexity, TaskComplexity::Moderate);
    assert_eq!(full.token_budget, 35_000);
    fx.cleanup();
}

/// T15 — EXECUTE task context renders the TDG summary, bracket
/// order list, current node, and constraints section.
#[test]
fn t15_execute_context_rendering() {
    let fx = fixture("t15", true, &INDEXED_FILES);
    let (alpha, alpha_test) = {
        let conn = fx.services.conn.lock().unwrap();
        entity_pair(&conn, "alpha")
    };
    let (beta, greet) = {
        let conn = fx.services.conn.lock().unwrap();
        (first_entity(&conn, "beta"), first_entity(&conn, "greet"))
    };
    let validated = make_plan(
        vec![
            vnode(0, &alpha, 0, false),
            vnode(1, &beta, 0, false),
            vnode(2, &greet, 0, false),
            vnode(3, &alpha_test, 0, true),
        ],
        vec![
            vedge(1, 0, PlanEdgeType::DependsOn),
            vedge(3, 0, PlanEdgeType::Tests),
        ],
        vec![vec![0, 2], vec![1], vec![3]],
        vec![0, 2, 1, 3],
        TaskComplexity::Moderate,
    );
    let full = {
        let conn = fx.services.conn.lock().unwrap();
        build_tdg(
            &conn,
            &validated,
            dummy_task_plan(fx.session_id),
            None,
            None,
            1.0,
            &agent_core::config::BudgetConfig::default(),
        )
    };
    let config = test_config();
    let assignment = test_assignment();
    let mut state = PhaseStateMachine::new(
        fx.session_id,
        "execute context".to_string(),
        &config.phases,
        &assignment,
        fx.tracer.clone(),
    );
    state.current_phase = Phase::Execute;
    state.plan_state.task_plan_full = Some(full);
    state.plan_state.constraint_document = Some(agent_core::types::ConstraintDocument {
        constraints: vec![agent_core::types::Constraint {
            constraint_id: agent_core::types::ConstraintId::new(),
            priority: 1,
            category: agent_core::types::ConstraintCategory::Scope,
            description: "only fixture entities may be edited".to_string(),
            machine_checkable: false,
            machine_check_spec: None,
            source: "unit test".to_string(),
            violation_count: 0,
        }],
        extraction_complete: true,
        constraint_count: 1,
    });
    let state_ref = &state;
    let pin = BudgetPin {
        state: BudgetState::Nominal,
        pct_used: 0,
    };
    let (messages, estimate) = assemble(state_ref, &[], &pin, None, None);
    let content = messages
        .iter()
        .map(|m| m.content.clone())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        content.contains("CURRENT NODE (1 of 4)"),
        "current node header (prompt v4): {content}"
    );
    assert!(
        content.contains("COMPLETED:"),
        "completed section: {content}"
    );
    assert!(content.contains(&alpha), "current node is topo[0]");
    assert!(content.contains("Constraints (1):"), "constraints section");
    assert!(estimate < 16_000, "fits EXECUTE window: {estimate}");
    fx.cleanup();
}
