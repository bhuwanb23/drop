#![allow(clippy::unwrap_used, clippy::panic, clippy::expect_used)]
//! Sub-phase 3.4 ORIENT loop tests T1, T6–T8, T10, T11, T13, T14:
//! mock-scripted turns over the indexed tool fixture (extractor /
//! hints unit tests T2–T5, T9, T12, T15 live in orient_unit_tests.rs).

mod common;

use agent_core::types::Phase;
use common::orient_harness::{plan_tail, setup, text_action, tool_action, tools_action};
use common::tool_fixture::{fenced_plan, first_entity};
use serde_json::{json, Value};

/// T1 — end-to-end: good turn-1 plan transitions to PLAN and emits
/// exactly one ORIENT_COMPLETE (unforced, JsonBlock).
#[tokio::test]
async fn t1_end_to_end_complete() {
    let mut h = setup("t1", "add a greeting helper", None).await;
    let (alpha, alpha_test) = h.names("alpha");
    let mut actions = vec![text_action(&fenced_plan(
        &[&alpha],
        &[&alpha_test],
        "Simple",
    ))];
    actions.extend(plan_tail());
    h.script(actions).await;
    let _ = h.run().await;
    assert!(h.state.orient_state.task_plan.is_some());
    assert_eq!(h.trace_count("ORIENT_COMPLETE"), 1);
    let payload = h.complete_payload();
    assert!(payload.contains("\"forced_completion\":false"), "{payload}");
    assert!(payload.contains("JSON_BLOCK"), "{payload}");
    assert_eq!(h.state.phase_history[0].phase, Phase::Orient);
    assert!(h.state.phase_history[0].exited_at.is_some());
    h.cleanup();
}

/// T6 — low-quality turn (hallucinated entities on a populated
/// graph) continues with an evidence hint; turn 2 transitions.
#[tokio::test]
async fn t6_low_quality_continues() {
    let mut h = setup("t6", "add a helper", None).await;
    let (alpha, alpha_test) = h.names("alpha");
    let bad = fenced_plan(&["totally::made::up"], &[], "Simple");
    let good = fenced_plan(&[&alpha], &[&alpha_test], "Simple");
    let mut actions = vec![text_action(&bad), text_action(&good)];
    actions.extend(plan_tail());
    h.script(actions).await;
    let _ = h.run().await;
    assert_eq!(h.state.turn_counters.orient_turns, 2);
    assert_eq!(h.trace_count("ORIENT_TURN_STARTED"), 2);
    // Turn 1 made no tool calls, so the zero-tools correction is
    // the guidance pushed into the turn-2 request.
    assert!(
        h.bodies().contains("Start with search_code"),
        "zero-tools guidance"
    );
    h.cleanup();
}

/// T7 — final turn forces completion with the best candidate.
#[tokio::test]
async fn t7_final_turn_forced() {
    let mut h = setup("t7", "add a helper", Some(2)).await;
    let bad = fenced_plan(&["totally::made::up"], &[], "Simple");
    let mut actions = vec![text_action(&bad), text_action(&bad)];
    actions.extend(plan_tail());
    h.script(actions).await;
    let _ = h.run().await;
    assert_eq!(h.trace_count("ORIENT_COMPLETE"), 1);
    let payload = h.complete_payload();
    assert!(payload.contains("\"forced_completion\":true"), "{payload}");
    assert!(payload.contains("\"turns_used\":2"), "{payload}");
    assert_eq!(h.state.phase_history[0].phase, Phase::Orient);
    assert!(h.state.phase_history[0].exited_at.is_some());
    h.cleanup();
}

/// T8 — tool outputs accumulate across turns; later contexts carry
/// the "Previously found:" section with the accumulated names.
#[tokio::test]
async fn t8_accumulation_across_turns() {
    let mut h = setup("t8", "find the greeting code", None).await;
    let (alpha, alpha_test) = h.names("alpha");
    let beta = {
        let conn = h.fx.services.conn.lock().unwrap();
        first_entity(&conn, "beta")
    };
    let good = fenced_plan(&[&alpha], &[&alpha_test], "Simple");
    let mut actions = vec![
        tools_action(&[
            ("search_code", json!({"query": "greet"})),
            ("get_entity", json!({"name": alpha})),
            ("get_callers", json!({"entity": alpha})),
        ]),
        text_action("still looking"),
        tool_action("get_entity", json!({"name": beta})),
        text_action("more prose"),
        text_action(&good),
    ];
    actions.extend(plan_tail());
    h.script(actions).await;
    let _ = h.run().await;
    let found: Vec<&str> = h
        .state
        .orient_state
        .found_entities
        .iter()
        .map(|e| e.qualified_name.as_str())
        .collect();
    assert!(
        found.contains(&alpha.as_str()),
        "alpha accumulated: {found:?}"
    );
    assert!(
        found.contains(&beta.as_str()),
        "beta accumulated: {found:?}"
    );
    assert!(found.len() >= 3, "callers/search add more: {found:?}");
    let bodies = h.bodies();
    assert!(
        bodies.contains("Previously found:"),
        "turn 2+ context section"
    );
    assert!(bodies.contains(&alpha), "accumulated name in context");
    assert!(h
        .state
        .orient_state
        .search_queries_made
        .iter()
        .any(|q| q == "greet"));
    h.cleanup();
}

/// T10 — Moderate task guard: a quality plan after 1 tool call is
/// held; after 3+ calls it transitions.
#[tokio::test]
async fn t10_moderate_guard() {
    let mut h = setup("t10", "refactor the alpha helper across files", None).await;
    let (alpha, alpha_test) = h.names("alpha");
    let good = fenced_plan(&[&alpha], &[&alpha_test], "Moderate");
    let mut actions = vec![
        tool_action("search_code", json!({"query": "alpha"})),
        text_action(&good),
        tools_action(&[
            ("search_code", json!({"query": "beta"})),
            ("get_entity", json!({"name": alpha})),
            ("get_callers", json!({"entity": alpha})),
        ]),
        text_action(&good),
    ];
    actions.extend(plan_tail());
    h.script(actions).await;
    let _ = h.run().await;
    assert_eq!(h.state.turn_counters.orient_turns, 2);
    let payload = h.complete_payload();
    assert!(payload.contains("\"total_tool_calls\":4"), "{payload}");
    h.cleanup();
}

/// T11 — edit_file in ORIENT draws a phase_violation listing the
/// read-only tools; the loop warns and continues, then accepts
/// the next turn's plan.
#[tokio::test]
async fn t11_violation_warns_and_continues() {
    let mut h = setup("t11", "add a helper", None).await;
    let (alpha, alpha_test) = h.names("alpha");
    let good = fenced_plan(&[&alpha], &[&alpha_test], "Simple");
    let mut actions = vec![
        tool_action(
            "edit_file",
            json!({"file_path": "src/lib.rs", "old_text": "a", "new_text": "b"}),
        ),
        text_action("editing now"),
        text_action(&good),
    ];
    actions.extend(plan_tail());
    h.script(actions).await;
    let _ = h.run().await;
    assert_eq!(h.state.orient_state.violation_count, 1);
    assert_eq!(h.state.turn_counters.orient_turns, 2);
    let bodies = h.bodies();
    assert!(
        bodies.contains("phase_violation"),
        "violation result injected"
    );
    assert!(bodies.contains("list_files"), "allowed tools listed");
    assert!(
        bodies.contains("not available in ORIENT"),
        "warning guidance pushed"
    );
    h.cleanup();
}

/// T13 — post-transition PLAN context carries the DFPEP seed
/// (not the unavailable placeholder) on the indexed graph.
#[tokio::test]
async fn t13_dfpep_populated_post_transition() {
    let mut h = setup("t13", "add a greeting helper", None).await;
    let (alpha, alpha_test) = h.names("alpha");
    let mut actions = vec![text_action(&fenced_plan(
        &[&alpha],
        &[&alpha_test],
        "Simple",
    ))];
    actions.extend(plan_tail());
    h.script(actions).await;
    let _ = h.run().await;
    let last = h
        .mock
        .as_ref()
        .unwrap()
        .request_bodies()
        .last()
        .map(Value::to_string)
        .unwrap_or_default();
    assert!(
        !last.contains("dependency analysis unavailable"),
        "DFPEP seeded"
    );
    assert!(
        last.contains(&alpha),
        "PLAN context seeded with plan entities"
    );
    h.cleanup();
}

/// T14 — trace completeness over a 3-turn script (S3 prose,
/// S1 hallucinated, S1 good): 3 starts, 3 attempts (1 failed),
/// 1 complete with turns_used=3, tool rows in ORIENT.
#[tokio::test]
async fn t14_trace_completeness() {
    let mut h = setup("t14", "add a helper", None).await;
    let (alpha, alpha_test) = h.names("alpha");
    let bad = fenced_plan(&["totally::made::up"], &[], "Simple");
    let good = fenced_plan(&[&alpha], &[&alpha_test], "Simple");
    let mut actions = vec![
        tool_action("search_code", json!({"query": "alpha"})),
        text_action("just prose, no plan"),
        text_action(&bad),
        text_action(&good),
    ];
    actions.extend(plan_tail());
    h.script(actions).await;
    let _ = h.run().await;
    assert_eq!(h.trace_count("ORIENT_TURN_STARTED"), 3);
    assert_eq!(h.trace_count("ORIENT_EXTRACTION_ATTEMPTED"), 3);
    let failed_attempts: i64 = h
        .conn
        .query_row(
            "SELECT COUNT(*) FROM action_trace \
             WHERE action_type = 'ORIENT_EXTRACTION_ATTEMPTED' \
             AND payload LIKE '%\"succeeded\":false%'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(failed_attempts, 1, "turn 1 heuristic attempt");
    assert_eq!(h.trace_count("ORIENT_COMPLETE"), 1);
    let payload = h.complete_payload();
    assert!(payload.contains("\"turns_used\":3"), "{payload}");
    let orient_tool_rows: i64 = h
        .conn
        .query_row(
            "SELECT COUNT(*) FROM action_trace \
             WHERE phase = 'ORIENT' AND action_type = 'TOOL_CALL'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert!(orient_tool_rows >= 1, "tool rows carry ORIENT phase");
    h.cleanup();
}
