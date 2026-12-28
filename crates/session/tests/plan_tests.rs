#![allow(clippy::unwrap_used, clippy::panic, clippy::expect_used)]
//! Sub-phase 3.5 PLAN loop tests T1–T5, T13, T14, T16–T18:
//! scripted ORIENT + PLAN-A/B/C structured sequences over the
//! indexed fixture (TDG builder unit tests T6–T12, T15 live in
//! tdg_unit_tests.rs).

mod common;

use agent_core::types::Phase;
use common::orient_harness::{a_output, b_output, orient_text, structured_action, valid_plan_json};
use common::orient_harness::{plan_tail, setup, text_action};
use common::tool_fixture::first_entity;
use serde_json::{json, Value};

#[tokio::test]
async fn t1_plan_a_extracts_constraints() {
    let mut h = setup("t1", "fix the alpha helper", None).await;
    let (alpha, alpha_test) = h.names("alpha");
    let beta = h.beta_name();
    let greet = h.greet_name();
    let a = a_output(&[
        (
            "type_contract",
            "alpha() must keep returning i32",
            "src/lib.rs:3",
        ),
        (
            "scope",
            "Only alpha and beta may be edited",
            "task description",
        ),
    ]);
    let b = b_output(true, vec![], &[alpha.clone(), beta.clone()]);
    let mut actions = vec![
        text_action(&orient_text(&[&alpha, &beta], &[&alpha_test], "Moderate")),
        structured_action(&a),
        structured_action(&b),
        structured_action(&valid_plan_json(&alpha, &beta, &greet, &alpha_test)),
    ];
    actions.extend(plan_tail());
    h.script(actions).await;
    let _ = h.run().await;
    let doc = h.state.plan_state.constraint_document.clone().expect("doc");
    assert_eq!(doc.constraints.len(), 2);
    assert!(doc.extraction_complete);
    assert_eq!(doc.constraint_count, 2);
    assert_eq!(h.trace_count("PLAN_A_CONSTRAINTS_EXTRACTED"), 1);
    assert!(h.state.plan_state.task_plan_full.is_some());
    h.cleanup();
}

/// T2 — empty PLAN-A constraints do not block the protocol.
#[tokio::test]
async fn t2_empty_constraints_proceed() {
    let mut h = setup("t2", "fix the alpha helper", None).await;
    let (alpha, alpha_test) = h.names("alpha");
    let beta = h.beta_name();
    let greet = h.greet_name();
    let mut actions = vec![
        text_action(&orient_text(&[&alpha, &beta], &[&alpha_test], "Moderate")),
        structured_action(&a_output(&[])),
        structured_action(&b_output(true, vec![], std::slice::from_ref(&alpha))),
        structured_action(&valid_plan_json(&alpha, &beta, &greet, &alpha_test)),
    ];
    actions.extend(plan_tail());
    h.script(actions).await;
    let _ = h.run().await;
    let doc = h.state.plan_state.constraint_document.clone().expect("doc");
    assert!(doc.constraints.is_empty());
    assert!(h.state.plan_state.task_plan_full.is_some());
    h.cleanup();
}

/// T3 — PLAN-B clean pass carries through to PLAN-C.
#[tokio::test]
async fn t3_plan_b_clean_pass() {
    let mut h = setup("t3", "fix the alpha helper", None).await;
    let (alpha, alpha_test) = h.names("alpha");
    let beta = h.beta_name();
    let greet = h.greet_name();
    let mut actions = vec![
        text_action(&orient_text(&[&alpha, &beta], &[&alpha_test], "Moderate")),
        structured_action(&a_output(&[("scope", "edit alpha only", "task")])),
        structured_action(&b_output(true, vec![], &[alpha.clone(), beta.clone()])),
        structured_action(&valid_plan_json(&alpha, &beta, &greet, &alpha_test)),
    ];
    actions.extend(plan_tail());
    h.script(actions).await;
    let _ = h.run().await;
    let validation = h
        .state
        .plan_state
        .validation_result
        .clone()
        .expect("validation");
    assert!(validation.passed);
    assert!(validation.violations.is_empty());
    assert!(h.bodies().contains("PLAN STEP C"));
    h.cleanup();
}

/// T4 — PLAN-B violation adds the missing caller to the PLAN-C
/// approved entity list.
#[tokio::test]
async fn t4_plan_b_violation_updates_list() {
    let mut h = setup("t4", "fix the alpha helper", None).await;
    let (alpha, alpha_test) = h.names("alpha");
    let beta = h.beta_name();
    let greet = h.greet_name();
    let violation = json!({
        "constraint_type": "type_contract",
        "constraint_description": "callers of alpha must be updated",
        "violation": "beta caller not included in entity list",
        "required_correction": "Add beta to the entity list"
    });
    let mut actions = vec![
        text_action(&orient_text(&[&alpha], &[&alpha_test], "Moderate")),
        structured_action(&a_output(&[(
            "type_contract",
            "alpha() callers depend on its i32 return",
            "src/lib.rs:3",
        )])),
        structured_action(&b_output(
            false,
            vec![violation],
            &[alpha.clone(), beta.clone()],
        )),
        structured_action(&valid_plan_json(&alpha, &beta, &greet, &alpha_test)),
    ];
    actions.extend(plan_tail());
    h.script(actions).await;
    let _ = h.run().await;
    let validation = h
        .state
        .plan_state
        .validation_result
        .clone()
        .expect("validation");
    assert!(!validation.passed);
    assert_eq!(validation.violations.len(), 1);
    let c_request = h
        .mock
        .as_ref()
        .unwrap()
        .request_bodies()
        .iter()
        .map(Value::to_string)
        .find(|body| body.contains("PLAN STEP C"))
        .expect("PLAN-C request");
    assert!(c_request.contains(&beta), "approved list reaches PLAN-C");
    h.cleanup();
}

/// T5 — Simple combined call produces a 3-node/2-edge TDG with
/// no graph-missing nodes on the fixture graph.
#[tokio::test]
async fn t5_plan_c_produces_valid_tdg() {
    let mut h = setup("t5", "fix the alpha helper", None).await;
    let (alpha, alpha_test) = h.names("alpha");
    let beta = h.beta_name();
    let greet = h.greet_name();
    let mut actions = vec![
        text_action(&orient_text(&[&alpha], &[&alpha_test], "Simple")),
        structured_action(&valid_plan_json(&alpha, &beta, &greet, &alpha_test)),
    ];
    actions.extend(plan_tail());
    h.script(actions).await;
    let _ = h.run().await;
    let full = h.state.plan_state.task_plan_full.clone().expect("full");
    assert_eq!(full.nodes.len(), 3);
    assert_eq!(full.edges.len(), 2);
    assert!(full.nodes.iter().all(|n| !n.knowledge_graph_missing));
    assert!(full.knowledge_graph_missing_nodes.is_empty());
    h.cleanup();
}

/// T13 — ConstraintDocument persisted to task_plans and injected
/// into EXECUTE context (compaction re-injection is Phase 7).
#[tokio::test]
async fn t13_constraint_document_persisted() {
    let mut h = setup("t13", "fix the alpha helper", None).await;
    let (alpha, alpha_test) = h.names("alpha");
    let beta = h.beta_name();
    let greet = h.greet_name();
    let mut actions = vec![
        text_action(&orient_text(&[&alpha, &beta], &[&alpha_test], "Moderate")),
        structured_action(&a_output(&[
            (
                "scope",
                "Only alpha and beta may be edited",
                "task description",
            ),
            (
                "business_rule",
                "alpha stays a pure function",
                "src/lib.rs:1",
            ),
        ])),
        structured_action(&b_output(true, vec![], std::slice::from_ref(&alpha))),
        structured_action(&valid_plan_json(&alpha, &beta, &greet, &alpha_test)),
    ];
    actions.extend(plan_tail());
    h.script(actions).await;
    let _ = h.run().await;
    let stored: Option<String> = h
        .conn
        .query_row(
            "SELECT constraint_document FROM task_plans LIMIT 1",
            [],
            |row| row.get(0),
        )
        .unwrap();
    let stored = stored.expect("constraint_document column written");
    let parsed: Value = serde_json::from_str(&stored).unwrap();
    assert_eq!(
        parsed
            .pointer("/constraints")
            .and_then(Value::as_array)
            .map(Vec::len),
        Some(2)
    );
    assert!(h.bodies().contains("Constraints (2):"), "EXECUTE injection");
    h.cleanup();
}

/// T14 — Simple task: one combined PLAN turn; all three step
/// trace events logged from the single call.
#[tokio::test]
async fn t14_simple_combined_protocol() {
    let mut h = setup("t14", "fix the alpha helper", None).await;
    let (alpha, alpha_test) = h.names("alpha");
    let beta = h.beta_name();
    let greet = h.greet_name();
    let mut actions = vec![
        text_action(&orient_text(&[&alpha], &[&alpha_test], "Simple")),
        structured_action(&valid_plan_json(&alpha, &beta, &greet, &alpha_test)),
    ];
    actions.extend(plan_tail());
    h.script(actions).await;
    let _ = h.run().await;
    assert_eq!(h.state.turn_counters.turns_for(Phase::Plan), 1);
    assert_eq!(h.trace_count("PLAN_A_CONSTRAINTS_EXTRACTED"), 1);
    assert_eq!(h.trace_count("PLAN_B_VALIDATION_RESULT"), 1);
    assert_eq!(h.trace_count("PLAN_C_STRUCTURED_OUTPUT_RESULT"), 1);
    h.cleanup();
}

/// T16 — PLAN token accounting lands in the tracker, the
/// session row, and the PlanComplete trace payload.
#[tokio::test]
async fn t16_plan_token_accounting() {
    let mut h = setup("t16", "fix the alpha helper", None).await;
    let (alpha, alpha_test) = h.names("alpha");
    let beta = h.beta_name();
    let greet = h.greet_name();
    let mut actions = vec![
        text_action(&orient_text(&[&alpha, &beta], &[&alpha_test], "Moderate")),
        structured_action(&a_output(&[("scope", "edit alpha only", "task")])),
        structured_action(&b_output(true, vec![], std::slice::from_ref(&alpha))),
        structured_action(&valid_plan_json(&alpha, &beta, &greet, &alpha_test)),
    ];
    actions.extend(plan_tail());
    h.script(actions).await;
    let _ = h.run().await;
    let plan_tokens = h.state.plan_state.plan_tokens_total;
    assert!(plan_tokens > 0, "PLAN steps accounted tokens");
    let payload_text: String = h
        .conn
        .query_row(
            "SELECT payload FROM action_trace WHERE action_type = 'PLAN_COMPLETE' LIMIT 1",
            [],
            |row| row.get(0),
        )
        .unwrap();
    let payload: Value = serde_json::from_str(&payload_text).unwrap();
    assert_eq!(
        payload.pointer("/total_tokens").and_then(Value::as_u64),
        Some(u64::from(plan_tokens))
    );
    let session_tokens: i64 = h
        .conn
        .query_row("SELECT tokens_used FROM sessions LIMIT 1", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert!(session_tokens > 0);
    h.cleanup();
}

/// T17 — PLAN-C invalid on every attempt: PLAN fails after the
/// turn limit, session FAILED (pha_loop T9 shape).
trait Names {
    fn beta_name(&self) -> String;
    fn greet_name(&self) -> String;
}

impl Names for common::orient_harness::Harness {
    fn beta_name(&self) -> String {
        let conn = self.fx.services.conn.lock().unwrap();
        first_entity(&conn, "beta")
    }

    fn greet_name(&self) -> String {
        let conn = self.fx.services.conn.lock().unwrap();
        first_entity(&conn, "greet")
    }
}
