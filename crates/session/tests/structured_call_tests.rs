#![allow(clippy::unwrap_used, clippy::panic, clippy::expect_used)]
//! Guide tests 6–9, 14–16 for structured output (sub-phase 2.5) against
//! the mock Ollama server. Test 16 adapted: no PLAN orchestration/TUI/
//! task_plans writer yet (Phase 3) — asserts response + trace rows.

mod common;

use std::sync::atomic::AtomicU32;
use std::sync::Arc;

use agent_core::trace::{create_session, Tracer};
use agent_core::types::Phase;
use common::*;
use serde_json::{json, Value};
use session::ollama::llm::{ChatMessage, ModelRequest, TokenSinks};
use session::structured_output::call::{call_complete_structured, StructuredCallOptions};
use session::structured_output::prompt::{NoFewShotPolicy, FEW_SHOT_EXAMPLE};
use session::structured_output::validate::{partial_recovery, NoopQualifiedNameChecker};
use uuid::Uuid;

const MODEL: &str = "test-model-t2:latest";

fn valid_plan() -> Value {
    serde_json::from_str(FEW_SHOT_EXAMPLE).expect("few-shot example parses")
}

/// One non-streaming `/api/chat` response carrying `content`.
fn chat_action(content: &str, prompt_tokens: u64, completion_tokens: u64) -> MockAction {
    let body = json!({
        "model": MODEL,
        "message": {"role": "assistant", "content": content},
        "done": true,
        "prompt_eval_count": prompt_tokens,
        "eval_count": completion_tokens,
    });
    MockAction::Ndjson {
        lines: vec![body.to_string()],
        chunk_delay_ms: 0,
    }
}
fn plan_request() -> ModelRequest {
    ModelRequest::new(
        Phase::Plan,
        vec![ChatMessage::user("produce the edit plan as JSON")],
    )
}
fn opts(max_corrections: u32) -> StructuredCallOptions<'static> {
    static FEW_SHOT: NoFewShotPolicy = NoFewShotPolicy;
    static CHECKER: NoopQualifiedNameChecker = NoopQualifiedNameChecker;
    StructuredCallOptions {
        max_corrections,
        few_shot: &FEW_SHOT,
        name_checker: &CHECKER,
    }
}

/// Build an N-node plan programmatically (valid unless mutated).
fn n_node_plan(count: usize) -> Value {
    let nodes: Vec<Value> = (0..count)
        .map(|i| {
            json!({
                "node_id": i,
                "entity_name": format!("entity{i}"),
                "qualified_name": format!("crate::module{i}::entity{i}"),
                "file_path": format!("src/module{i}.rs"),
                "change_type": "Fix",
                "change_description": format!("Fix entity {i} to handle the new input contract"),
                "covering_tests": [],
                "estimated_complexity_score": 2,
                "community_id": 1,
                "is_database_entity": false,
                "is_test_entity": false,
                "must_edit": true,
            })
        })
        .collect();
    let topo: Vec<u32> = (0..count as u32).collect();
    let groups: Vec<Vec<u32>> = topo.iter().map(|id| vec![*id]).collect();
    json!({
        "nodes": nodes,
        "edges": [],
        "parallel_groups": groups,
        "topological_order": topo,
        "complexity": "Simple",
        "token_budget": 15000,
        "multi_agent_viable": false,
        "estimated_turns": 4,
    })
}
#[tokio::test]
async fn g06_one_correction_succeeds_with_targeted_prompt() {
    let mut invalid = valid_plan();
    invalid["nodes"][0]["change_type"] = json!("BugFix");
    let invalid_text = invalid.to_string();
    let valid_text = valid_plan().to_string();
    let mock = MockServer::spawn(vec![
        chat_action(&invalid_text, 100, 40),
        chat_action(&valid_text, 120, 45),
    ])
    .await;
    let tracer = test_tracer();
    let client = build_client(
        mock.addr(),
        "0.17.3",
        &test_config(),
        test_budget(100_000),
        tracer,
        TokenSinks::default(),
    );
    let response = call_complete_structured(&client, plan_request(), &opts(3))
        .await
        .unwrap();
    assert_eq!(response.correction_attempts, 1);
    let plan = response.value.expect("second attempt valid");
    assert_eq!(plan.nodes.len(), 2);
    assert!(!response.extraction_used);

    let bodies = mock.request_bodies();
    assert_eq!(bodies.len(), 2);
    assert_eq!(bodies[0]["stream"], false);
    let temperature = bodies[0]["options"]["temperature"]
        .as_f64()
        .expect("temperature");
    assert!(
        (temperature - 0.1).abs() < 1e-6,
        "temperature {temperature}"
    );
    let second_messages = bodies[1]["messages"].as_array().expect("messages");
    let correction = second_messages
        .iter()
        .filter_map(|m| m["content"].as_str())
        .find(|c| c.contains("Corrected JSON:"))
        .expect("correction prompt present");
    assert!(
        correction.contains("/nodes/0/change_type"),
        "prompt must target the failing field: {correction}"
    );
    assert!(correction.contains("Preserves all other fields exactly as they were"));
    assert!(
        second_messages
            .iter()
            .filter_map(|m| m["content"].as_str())
            .any(|c| c.contains("BugFix")),
        "assistant echo of the invalid response must be present"
    );
}
#[tokio::test]
async fn g07_exhaustion_falls_back_to_extraction() {
    let prose = "Plan: first fix auth::token::validate in src/auth/token.rs, then update \
                 api::middleware::authenticate. This is a simple change.";
    let mock = MockServer::spawn(vec![chat_action(prose, 90, 30)]).await;
    let tracer = test_tracer();
    let client = build_client(
        mock.addr(),
        "0.17.3",
        &test_config(),
        test_budget(100_000),
        tracer,
        TokenSinks::default(),
    );
    let response = call_complete_structured(&client, plan_request(), &opts(3))
        .await
        .unwrap();
    assert_eq!(response.correction_attempts, 3);
    assert!(response.extraction_used);
    let plan = response.value.expect("extraction recovered a plan");
    assert!(plan.fallback_extraction_used);
    assert!(plan.fallback_confidence > 0.0);
    assert_eq!(plan.nodes.len(), 2);
    assert_eq!(plan.nodes[0].qualified_name, "auth::token::validate");
    assert_eq!(mock.request_bodies().len(), 4, "1 initial + 3 corrections");
}
#[tokio::test]
async fn g08_regression_stops_corrections_early() {
    // Attempt 1: 3 blocking errors (bad enum on every node).
    let mut first = n_node_plan(3);
    for node in first["nodes"].as_array_mut().unwrap() {
        node["change_type"] = json!("BugFix");
    }
    // Attempt 2: 5 blocking errors (3 enum + bad edge ref + short topo).
    let mut second = n_node_plan(3);
    for node in second["nodes"].as_array_mut().unwrap() {
        node["change_type"] = json!("Nope");
    }
    second["edges"] = json!([{"from_node": 99, "to_node": 0, "edge_type": "Tests", "reason": "covers node zero"}]);
    second["topological_order"] = json!([0, 1]);
    let mock = MockServer::spawn(vec![
        chat_action(&first.to_string(), 100, 40),
        chat_action(&second.to_string(), 100, 40),
    ])
    .await;
    let tracer = test_tracer();
    let client = build_client(
        mock.addr(),
        "0.17.3",
        &test_config(),
        test_budget(100_000),
        tracer,
        TokenSinks::default(),
    );
    let response = call_complete_structured(&client, plan_request(), &opts(3))
        .await
        .unwrap();
    assert_eq!(
        mock.request_bodies().len(),
        2,
        "regression must skip remaining attempts (initial + 1 correction)"
    );
    assert_eq!(response.correction_attempts, 1);
    assert!(
        response.extraction_used,
        "regression escalates to extraction"
    );
    assert!(
        response.value.is_some(),
        "extraction recovers node names from JSON text"
    );
}
#[tokio::test]
async fn g09_partial_recovery_targets_only_broken_node() {
    let mut broken = n_node_plan(10);
    broken["nodes"][7]
        .as_object_mut()
        .unwrap()
        .remove("change_description");
    // Unit-level: recovery isolates exactly node 7's missing field.
    let partial = partial_recovery(&broken);
    assert_eq!(partial.valid_node_ids.len(), 9);
    assert!(!partial.valid_node_ids.contains(&7));
    assert_eq!(partial.invalid_fields, vec!["nodes[7].change_description"]);

    let fixed = n_node_plan(10);
    let mock = MockServer::spawn(vec![
        chat_action(&broken.to_string(), 200, 80),
        chat_action(&fixed.to_string(), 200, 80),
    ])
    .await;
    let tracer = test_tracer();
    let client = build_client(
        mock.addr(),
        "0.17.3",
        &test_config(),
        test_budget(100_000),
        tracer,
        TokenSinks::default(),
    );
    let response = call_complete_structured(&client, plan_request(), &opts(3))
        .await
        .unwrap();
    assert_eq!(response.correction_attempts, 1);
    let plan = response.value.expect("corrected plan");
    assert_eq!(plan.nodes.len(), 10);

    let bodies = mock.request_bodies();
    let correction = bodies[1]["messages"]
        .as_array()
        .expect("messages")
        .iter()
        .filter_map(|m| m["content"].as_str())
        .find(|c| c.contains("Corrected JSON:"))
        .expect("correction prompt");
    assert!(
        correction.contains("nodes[7].change_description"),
        "{correction}"
    );
    assert!(correction.contains("preserved exactly"), "{correction}");
    assert!(
        !correction.contains("nodes[3]"),
        "valid nodes must not be flagged: {correction}"
    );
}
#[tokio::test]
async fn g14_token_counting_matches_mock_and_budget() {
    let mock = MockServer::spawn(vec![chat_action(&valid_plan().to_string(), 321, 54)]).await;
    let tracer = test_tracer();
    let budget = test_budget(100_000);
    let client = build_client(
        mock.addr(),
        "0.17.3",
        &test_config(),
        budget.clone(),
        tracer,
        TokenSinks::default(),
    );
    let response = call_complete_structured(&client, plan_request(), &opts(3))
        .await
        .unwrap();
    assert_eq!(response.prompt_tokens, 321);
    assert_eq!(response.completion_tokens, 54);
    let used = budget.lock().unwrap().tokens_used;
    assert_eq!(
        used, 375,
        "prompt + completion must reach the BudgetTracker"
    );
}
#[tokio::test]
async fn g15_ollama_version_fallback_to_json_mode() {
    // Old Ollama: "format": "json" fallback, same validation outcome.
    let mock = MockServer::spawn(vec![chat_action(&valid_plan().to_string(), 100, 40)]).await;
    let tracer = test_tracer();
    let client = build_client(
        mock.addr(),
        "0.4.0",
        &test_config(),
        test_budget(100_000),
        tracer,
        TokenSinks::default(),
    );
    let response = call_complete_structured(&client, plan_request(), &opts(3))
        .await
        .unwrap();
    assert!(response.value.is_some());
    assert_eq!(response.correction_attempts, 0);
    let bodies = mock.request_bodies();
    assert_eq!(
        bodies[0]["format"],
        json!("json"),
        "old version must use simple JSON mode"
    );

    // New Ollama: schema object.
    let mock = MockServer::spawn(vec![chat_action(&valid_plan().to_string(), 100, 40)]).await;
    let tracer = test_tracer();
    let client = build_client(
        mock.addr(),
        "0.17.3",
        &test_config(),
        test_budget(100_000),
        tracer,
        TokenSinks::default(),
    );
    let response = call_complete_structured(&client, plan_request(), &opts(3))
        .await
        .unwrap();
    assert!(response.value.is_some());
    let bodies = mock.request_bodies();
    let format = &bodies[0]["format"];
    assert!(
        format.is_object(),
        "schema mode must send a schema object: {format}"
    );
    assert!(format["properties"]["nodes"].is_object() || format["definitions"].is_object());
}
#[tokio::test]
async fn g16_full_structured_call_and_trace() {
    let dir = std::env::temp_dir().join(format!("agent-structured-g16-{}", Uuid::new_v4()));
    let db_path = dir.join("agent.db");
    let conn = agent_core::db::open(&db_path).unwrap();
    let config = test_config();
    let session = create_session(&conn, "g16 task", &dir, &config).unwrap();
    let tracer = Arc::new(Tracer::new(
        conn,
        session.session_id,
        None,
        None,
        Arc::new(AtomicU32::new(1)),
    ));
    let mock = MockServer::spawn(vec![chat_action(&valid_plan().to_string(), 150, 60)]).await;
    let client = build_client(
        mock.addr(),
        "0.17.3",
        &test_config(),
        test_budget(100_000),
        tracer.clone(),
        TokenSinks::default(),
    );
    let response = call_complete_structured(&client, plan_request(), &opts(3))
        .await
        .unwrap();
    assert!(response.validation_report.passed);
    let plan = response.value.expect("validated plan");
    assert_eq!(plan.nodes.len(), 2);
    assert_eq!(plan.nodes[0].qualified_name, "auth::token::validate");
    assert_eq!(
        plan.nodes[1].qualified_name,
        "api::middleware::authenticate"
    );
    assert_eq!(plan.topological_order, vec![0, 1]);
    drop(client);
    drop(tracer);

    let query_conn = rusqlite::Connection::open(&db_path).unwrap();
    let (count, payload): (i64, String) = query_conn
        .query_row(
            "SELECT COUNT(*), COALESCE(MAX(payload), '') FROM action_trace WHERE action_type = 'PLAN_PHASE_COMPLETED'",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!(count, 1);
    assert!(payload.contains("\"passed\":true"), "payload: {payload}");
    assert!(payload.contains("\"node_count\":2"), "payload: {payload}");
    let _ = std::fs::remove_dir_all(&dir);
}
