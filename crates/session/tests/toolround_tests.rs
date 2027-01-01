#![allow(clippy::unwrap_used, clippy::panic, clippy::expect_used)]
//! Guide tests 10–15, 17, 18 for tool calling (sub-phase 2.4). Guide
//! test 16 (Output-Fabrication) is deferred to Phase 4 SIM.

mod common;

use std::sync::{atomic::AtomicU32, Arc};

use agent_core::trace::{create_session, Tracer};
use agent_core::types::Phase;
use common::tool_fakes::*;
use common::*;
use serde_json::{json, Value};
use session::ollama::llm::{ChatMessage, ParsedToolCall, Role, TokenSinks};
use session::toolcall::dispatch::{Dispatcher, ToolCallOutcome, UnmetCriterion};
use session::toolcall::inject::{outcome_to_message, validate_history};
use session::toolcall::{run_turn, ToolRegistry};
use sha2::{Digest, Sha256};
use tools::ToolContent;
use uuid::Uuid;

const MODEL: &str = "test-model-t3:latest";

fn parsed_call(name: &str, arguments: Value) -> ParsedToolCall {
    ParsedToolCall {
        call_id: Uuid::new_v4(),
        tool_name: name.to_string(),
        raw_arguments_json: arguments.to_string(),
        arguments,
    }
}

fn tool_action(name: &str, arguments: Value) -> MockAction {
    MockAction::Ndjson {
        lines: vec![
            tool_chunk(MODEL, name, arguments),
            finish_line(MODEL, 10, 5),
        ],
        chunk_delay_ms: 0,
    }
}

fn text_action(text: &str) -> MockAction {
    MockAction::Ndjson {
        lines: vec![text_chunk(MODEL, text), finish_line(MODEL, 10, 5)],
        chunk_delay_ms: 0,
    }
}

#[tokio::test]
async fn g10_exact_repeat_call_is_blocked() {
    let mock = MockServer::spawn(vec![
        tool_action("get_entity", json!({"name": "validate"})),
        tool_action("get_entity", json!({"name": "validate"})),
        text_action("moving on"),
    ])
    .await;
    let tracer = test_tracer();
    let mut registry = ToolRegistry::new();
    let calls = register_recording(
        &mut registry,
        RecordingTool::success("get_entity", ToolContent::Json(json!({"name": "validate"}))),
    );
    let dispatcher = Dispatcher::with_defaults(registry, tracer.clone(), false);
    let ctx = fake_ctx(&tracer);
    let client = build_client(
        mock.addr(),
        "0.4.1",
        &test_config(),
        test_budget(100000),
        tracer.clone(),
        TokenSinks::default(),
    );
    let mut history = vec![ChatMessage::user("look at validate")];
    let outcome = run_turn(
        &client,
        &dispatcher,
        &ctx,
        &mut history,
        Phase::Execute,
        1,
        10,
        max_content_chars(),
        None,
    )
    .await
    .unwrap();
    assert_eq!(outcome.text, "moving on");
    assert_eq!(
        calls.lock().unwrap().len(),
        1,
        "second identical call must not execute"
    );
    let tool_messages: Vec<&ChatMessage> = history
        .iter()
        .filter(|message| message.role == Role::Tool)
        .collect();
    assert_eq!(tool_messages.len(), 2);
    assert!(tool_messages[0].content.contains("\"success\""));
    assert!(
        tool_messages[1].content.contains("loop_detected"),
        "{}",
        tool_messages[1].content
    );
    assert!(tool_messages[1]
        .content
        .contains("Identical call already made this turn"));
}

#[test]
fn g11_task_complete_gate_rejection_lists_unmet_criteria() {
    let tracer = test_tracer();
    let mut registry = ToolRegistry::new();
    let calls = register_recording(
        &mut registry,
        RecordingTool::success("task_complete", ToolContent::Empty),
    );
    let dispatcher = Dispatcher::new(
        registry,
        Arc::new(FakeGate(Err(vec![UnmetCriterion {
            criterion: "TESTS_PASS".to_string(),
            detail: "2 NEW_FAILURE tests remain".to_string(),
        }]))),
        Arc::new(FakePolicy(false)),
        tracer.clone(),
    );
    let ctx = fake_ctx(&tracer);
    let call = parsed_call("task_complete", json!({"summary": "done"}));
    let outcome = dispatcher.dispatch(&call, Phase::Verify, 1, &ctx);
    assert!(
        matches!(outcome, ToolCallOutcome::Rejected { .. }),
        "got {outcome:?}"
    );
    assert_eq!(calls.lock().unwrap().len(), 0, "gate blocks execution");
    let message = outcome_to_message(&call, &outcome, Phase::Verify, max_content_chars());
    let value: Value = serde_json::from_str(&message.content).unwrap();
    assert_eq!(value["status"], "rejected");
    assert_eq!(value["unmet_criteria"][0]["criterion"], "TESTS_PASS");
    assert!(value["unmet_criteria"][0]["detail"]
        .as_str()
        .unwrap()
        .contains("NEW_FAILURE"));
}

#[tokio::test]
async fn g12_task_complete_gate_pass_ends_turn() {
    let mock = MockServer::spawn(vec![tool_action(
        "task_complete",
        json!({"summary": "fixed auth"}),
    )])
    .await;
    let tracer = test_tracer();
    let mut registry = ToolRegistry::new();
    register_recording(
        &mut registry,
        RecordingTool::success("task_complete", ToolContent::Empty),
    );
    let dispatcher = Dispatcher::new(
        registry,
        Arc::new(FakeGate(Ok(()))),
        Arc::new(FakePolicy(false)),
        tracer.clone(),
    );
    let ctx = fake_ctx(&tracer);
    let client = build_client(
        mock.addr(),
        "0.4.1",
        &test_config(),
        test_budget(100000),
        tracer.clone(),
        TokenSinks::default(),
    );
    let mut history = vec![ChatMessage::user("fix auth")];
    let outcome = run_turn(
        &client,
        &dispatcher,
        &ctx,
        &mut history,
        Phase::Verify,
        1,
        10,
        max_content_chars(),
        None,
    )
    .await
    .unwrap();
    assert!(outcome.task_complete);
    assert_eq!(
        mock.recorded().len(),
        1,
        "turn ends without another model call"
    );
    let last = history.last().unwrap();
    assert_eq!(last.role, Role::Tool);
    assert!(last.content.contains("\"success\""), "{}", last.content);
}

#[test]
fn g13_oversized_result_is_truncated_with_marker() {
    let tracer = test_tracer();
    let mut registry = ToolRegistry::new();
    register_recording(
        &mut registry,
        RecordingTool::success("get_file", ToolContent::Text("x".repeat(50_000))),
    );
    let dispatcher = Dispatcher::with_defaults(registry, tracer.clone(), false);
    let ctx = fake_ctx(&tracer);
    let call = parsed_call("get_file", json!({"path": "big.rs"}));
    let outcome = dispatcher.dispatch(&call, Phase::Execute, 1, &ctx);
    assert!(
        matches!(outcome, ToolCallOutcome::Success(_)),
        "got {outcome:?}"
    );
    let message = outcome_to_message(&call, &outcome, Phase::Execute, max_content_chars());
    let limit = max_content_chars();
    assert!(message.content.contains("[truncated,"), "marker missing");
    assert!(
        message.content.chars().count() < limit + 100,
        "injected len {} vs limit {limit}",
        message.content.chars().count()
    );
    assert!(message.content.contains("characters omitted]"));
}

#[test]
fn g14_confirmation_allow_executes_elevated_tool() {
    let tracer = test_tracer();
    let mut registry = ToolRegistry::new();
    let calls = register_recording(
        &mut registry,
        RecordingTool::success("run_command", ToolContent::Json(json!({"exit_code": 0}))),
    );
    let dispatcher = Dispatcher::new(
        registry,
        Arc::new(FakeGate(Ok(()))),
        Arc::new(FakePolicy(true)),
        tracer.clone(),
    );
    let ctx = fake_ctx(&tracer);
    let call = parsed_call("run_command", json!({"command": "cargo test"}));
    let outcome = dispatcher.dispatch(&call, Phase::Execute, 1, &ctx);
    assert!(
        matches!(outcome, ToolCallOutcome::Success(_)),
        "got {outcome:?}"
    );
    assert_eq!(calls.lock().unwrap().len(), 1);
}

#[test]
fn g15_ci_default_deny_cancels_elevated_tool() {
    let tracer = test_tracer();
    let mut registry = ToolRegistry::new();
    let calls = register_recording(
        &mut registry,
        RecordingTool::success("run_command", ToolContent::Empty),
    );
    // with_defaults(false) == ci_mode_tier2_default "deny".
    let dispatcher = Dispatcher::with_defaults(registry, tracer.clone(), false);
    let ctx = fake_ctx(&tracer);
    let call = parsed_call("run_command", json!({"command": "rm -rf build"}));
    let outcome = dispatcher.dispatch(&call, Phase::Execute, 1, &ctx);
    assert!(
        matches!(outcome, ToolCallOutcome::Cancelled { .. }),
        "got {outcome:?}"
    );
    assert_eq!(calls.lock().unwrap().len(), 0);
    let message = outcome_to_message(&call, &outcome, Phase::Execute, max_content_chars());
    let value: Value = serde_json::from_str(&message.content).unwrap();
    assert_eq!(value["status"], "cancelled");
}

#[tokio::test]
async fn g17_history_integrity_over_three_rounds() {
    let mock = MockServer::spawn(vec![
        tool_action("search_code", json!({"query": "validate token"})),
        tool_action("get_entity", json!({"name": "validate"})),
        tool_action("list_files", json!({"path": "src"})),
        text_action("plan ready"),
    ])
    .await;
    let tracer = test_tracer();
    let mut registry = ToolRegistry::new();
    register_recording(
        &mut registry,
        RecordingTool::success("search_code", ToolContent::Json(json!({"results": []}))),
    );
    register_recording(
        &mut registry,
        RecordingTool::success("get_entity", ToolContent::Json(json!({"name": "validate"}))),
    );
    register_recording(
        &mut registry,
        RecordingTool::success("list_files", ToolContent::Json(json!({"files": []}))),
    );
    let dispatcher = Dispatcher::with_defaults(registry, tracer.clone(), false);
    let ctx = fake_ctx(&tracer);
    let client = build_client(
        mock.addr(),
        "0.4.1",
        &test_config(),
        test_budget(100000),
        tracer.clone(),
        TokenSinks::default(),
    );
    let mut history = vec![ChatMessage::user("orient me")];
    let outcome = run_turn(
        &client,
        &dispatcher,
        &ctx,
        &mut history,
        Phase::Orient,
        1,
        10,
        max_content_chars(),
        None,
    )
    .await
    .unwrap();
    assert_eq!(outcome.text, "plan ready");
    assert_eq!(outcome.rounds, 3);
    assert_eq!(
        history.len(),
        8,
        "1 original + 3×2 round messages + final text"
    );
    let expected_roles = [
        Role::User,
        Role::Assistant,
        Role::Tool,
        Role::Assistant,
        Role::Tool,
        Role::Assistant,
        Role::Tool,
        Role::Assistant,
    ];
    for (index, message) in history.iter().enumerate() {
        assert_eq!(message.role, expected_roles[index], "message {index}");
    }
    for pair in [(1usize, 2usize), (3, 4), (5, 6)] {
        let call_id = history[pair.0].tool_calls[0].call_id.to_string();
        assert_eq!(
            history[pair.1].tool_call_id.as_deref(),
            Some(call_id.as_str()),
            "tool result must reference its call"
        );
    }
    validate_history(&history).unwrap();
    let mut tampered = history.clone();
    tampered[2].tool_call_id = Some("00000000-0000-0000-0000-000000000000".to_string());
    assert!(validate_history(&tampered).is_err());
}

#[test]
fn g18_trace_events_complete_with_evidence_hashes() {
    let dir = std::env::temp_dir().join(format!("agent-toolcall-g18-{}", Uuid::new_v4()));
    let db_path = dir.join("agent.db");
    let conn = agent_core::db::open(&db_path).unwrap();
    let config = test_config();
    let session = create_session(&conn, "g18 task", &dir, &config).unwrap();
    let tracer = Arc::new(Tracer::new(
        conn,
        session.session_id,
        None,
        None,
        Arc::new(AtomicU32::new(1)),
    ));
    let mut registry = ToolRegistry::new();
    register_recording(
        &mut registry,
        RecordingTool::success("search_code", ToolContent::Json(json!({"results": [1, 2]}))),
    );
    register_recording(
        &mut registry,
        RecordingTool::success("get_entity", ToolContent::Json(json!({"name": "validate"}))),
    );
    let dispatcher = Dispatcher::with_defaults(registry, tracer.clone(), false);
    let ctx = fake_ctx(&tracer);
    let first = parsed_call("search_code", json!({"query": "validate"}));
    let second = parsed_call("get_entity", json!({"name": "validate"}));
    dispatcher.dispatch(&first, Phase::Execute, 7, &ctx);
    dispatcher.dispatch(&second, Phase::Execute, 7, &ctx);
    drop(dispatcher);
    drop(tracer);

    let query_conn = rusqlite::Connection::open(&db_path).unwrap();
    let mut stmt = query_conn
        .prepare(
            "SELECT action_type, tool_call_id, evidence_hash, tool_output FROM action_trace \
             WHERE action_type IN ('TOOL_CALL', 'TOOL_RESULT') ORDER BY sequence_number",
        )
        .unwrap();
    let rows: Vec<(String, String, String, Option<String>)> = stmt
        .query_map([], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
        })
        .unwrap()
        .map(|r| r.unwrap())
        .collect();
    assert_eq!(rows.len(), 4, "2 TOOL_CALL + 2 TOOL_RESULT, got {rows:?}");
    assert_eq!(rows[0].0, "TOOL_CALL");
    assert_eq!(rows[1].0, "TOOL_RESULT");
    assert_eq!(rows[2].0, "TOOL_CALL");
    assert_eq!(rows[3].0, "TOOL_RESULT");
    assert_eq!(rows[0].1, first.call_id.to_string());
    assert_eq!(rows[1].1, first.call_id.to_string());
    assert_eq!(rows[2].1, second.call_id.to_string());
    assert_eq!(rows[3].1, second.call_id.to_string());
    for result_row in [&rows[1], &rows[3]] {
        let tool_output = result_row.3.as_ref().expect("tool_output stored");
        let digest = Sha256::digest(tool_output.as_bytes());
        assert_eq!(
            result_row.2,
            format!("{digest:x}"),
            "evidence hash mismatch"
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}
