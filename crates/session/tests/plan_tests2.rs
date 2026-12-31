#![allow(clippy::unwrap_used, clippy::panic, clippy::expect_used)]
//! Sub-phase 3.5 PLAN loop tests T1–T5, T13, T14, T16–T18:
//! scripted ORIENT + PLAN-A/B/C structured sequences over the
//! indexed fixture (TDG builder unit tests T6–T12, T15 live in
//! tdg_unit_tests.rs).

mod common;

use agent_core::db;

use common::orient_harness::{node_json, orient_text, structured_action};
use common::orient_harness::{plan_tail, setup, setup_files, text_action};
use common::tool_fixture::first_entity;
use serde_json::json;
use session::pha::LoopResult;

#[tokio::test]
async fn t17_plan_c_failure_halts() {
    let mut h = setup("t17", "fix the alpha helper", None).await;
    let (alpha, alpha_test) = h.names("alpha");
    let mut actions = vec![text_action(&orient_text(
        &[&alpha],
        &[&alpha_test],
        "Simple",
    ))];
    for _ in 0..10 {
        actions.push(structured_action("not json at all"));
    }
    h.script(actions).await;
    let result = h.run().await;
    assert_eq!(result, LoopResult::Failed);
    assert_eq!(h.state.plan_state.structured_attempts, 3);
    let status: String = h
        .conn
        .query_row("SELECT status FROM sessions LIMIT 1", [], |row| row.get(0))
        .unwrap();
    assert_eq!(status, "FAILED");
    let failed_c: i64 = h
        .conn
        .query_row(
            "SELECT COUNT(*) FROM action_trace \
             WHERE action_type = 'PLAN_C_STRUCTURED_OUTPUT_RESULT' \
             AND payload LIKE '%\"success\":false%'",
            [],
            |row| row.get::<_, i64>(0),
        )
        .unwrap();
    assert_eq!(failed_c, 3);
    h.cleanup();
}

/// T18 — deterministic fixture: full PLAN on a validate-shaped
/// entity finds it in the graph; own-workspace variant gated.
#[tokio::test]
async fn t18_full_plan_deterministic_fixture() {
    const FILES: [(&str, &str); 2] = [
        (
            "Cargo.toml",
            "[package]\nname = \"fixture\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
        ),
        (
            "src/lib.rs",
            "pub fn validate() -> i32 { 1 }\n\
             pub fn handler() -> i32 { validate() }\n\n\
             #[cfg(test)]\nmod tests {\n    #[test]\n    fn validate_works() {\n        assert_eq!(super::validate(), 1);\n    }\n}\n",
        ),
    ];
    let mut h = setup_files("t18", "fix token expiry in validate", None, &FILES).await;
    let validate = {
        let conn = h.fx.services.conn.lock().unwrap();
        first_entity(&conn, "validate")
    };
    let plan = json!({
        "nodes": [node_json(0, "validate", &validate, "src/lib.rs", "Fix the expiry check in validate", vec![])],
        "edges": [], "parallel_groups": [[0]], "topological_order": [0],
        "complexity": "Simple", "token_budget": 15000,
        "multi_agent_viable": false, "estimated_turns": 2
    })
    .to_string();
    let mut actions = vec![
        text_action(&orient_text(&[&validate], &[], "Simple")),
        structured_action(&plan),
    ];
    actions.extend(plan_tail());
    h.script(actions).await;
    let _ = h.run().await;
    let full = h.state.plan_state.task_plan_full.clone().expect("full");
    assert_eq!(full.nodes.len(), 1);
    assert!(!full.nodes[0].knowledge_graph_missing);
    assert!(matches!(
        full.complexity,
        agent_core::types::TaskComplexity::Simple | agent_core::types::TaskComplexity::Moderate
    ));
    h.cleanup();

    if std::env::var("AGENT_OWN_CODEBASE_SMOKE").as_deref() == Ok("1") {
        let root = std::env::var("AGENT_SMOKE_ROOT").unwrap_or_else(|_| ".".to_string());
        let db_path = std::path::PathBuf::from(&root).join(db::DEFAULT_DB_REL_PATH);
        if db_path.exists() {
            let conn = db::open(&db_path).unwrap();
            let any: String = conn
                .query_row(
                    "SELECT qualified_name FROM code_entities \
                     WHERE is_test = 0 AND qualified_name LIKE '%validate%' LIMIT 1",
                    [],
                    |row| row.get::<_, String>(0),
                )
                .unwrap_or_else(|_| {
                    conn.query_row(
                        "SELECT qualified_name FROM code_entities LIMIT 1",
                        [],
                        |row| row.get::<_, String>(0),
                    )
                    .expect("own graph populated")
                });
            let validated = session::pha::tdg::minimal_plan(
                &session::pha::extract::fallback_task_plan(
                    agent_core::types::SessionId::new(),
                    &any,
                ),
                &agent_core::config::BudgetConfig::default(),
            );
            let _ = validated; // builder smoke below uses the real entity
            let mut plan = agent_core::types::ValidatedEditPlan::new(
                vec![agent_core::types::ValidatedTDGNode {
                    node_id: 0,
                    entity_name: any.rsplit("::").next().unwrap_or(&any).to_string(),
                    qualified_name: any.clone(),
                    file_path: String::new(),
                    change_type: agent_core::types::ChangeType::Fix,
                    change_description: "Smoke fix on own codebase entity".to_string(),
                    covering_tests: Vec::new(),
                    estimated_complexity_score: 1,
                    community_id: 0,
                    is_database_entity: false,
                    is_test_entity: false,
                    must_edit: true,
                }],
                Vec::new(),
                vec![vec![0]],
                vec![0],
                agent_core::types::TaskComplexity::Simple,
                15_000,
                false,
                1,
            );
            plan.token_budget = 15_000;
            let built = session::pha::tdg::build_tdg(
                &conn,
                &plan,
                session::pha::extract::fallback_task_plan(
                    agent_core::types::SessionId::new(),
                    "smoke",
                ),
                None,
                None,
                0.0,
                &agent_core::config::BudgetConfig::default(),
            );
            assert!(!built.nodes[0].knowledge_graph_missing);
        }
    }
}
