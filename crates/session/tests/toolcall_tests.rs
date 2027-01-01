#![allow(clippy::unwrap_used, clippy::panic, clippy::expect_used)]
//! Guide tests 1–9 for tool calling (sub-phase 2.4) over the 2.3 mock
//! Ollama server with recording fake tools.

mod common;

use std::sync::{Arc, Mutex};

use agent_core::types::Phase;
use common::tool_fakes::*;
use common::*;
use serde_json::{json, Value};
use session::ollama::llm::{ChatMessage, ParsedToolCall, TokenSinks};
use session::toolcall::dispatch::{Dispatcher, ToolCallOutcome};
use session::toolcall::inject::outcome_to_message;
use session::toolcall::{run_turn, ToolRegistry};
use tools::{ToolContent, ToolError};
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

#[tokio::test]
async fn g01_basic_tool_call_round_trip() {
    let mock = MockServer::spawn(vec![
        MockAction::Ndjson {
            lines: vec![
                tool_chunk(
                    MODEL,
                    "search_code",
                    json!({"query": "validate token", "scope": "signatures"}),
                ),
                finish_line(MODEL, 20, 8),
            ],
            chunk_delay_ms: 0,
        },
        MockAction::Ndjson {
            lines: vec![text_chunk(MODEL, "found it"), finish_line(MODEL, 30, 5)],
            chunk_delay_ms: 0,
        },
    ])
    .await;
    let tracer = test_tracer();
    let mut registry = ToolRegistry::new();
    register_recording(
        &mut registry,
        RecordingTool::success(
            "search_code",
            ToolContent::Json(json!({"results": [{"entity": "auth::validate"}]})),
        ),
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
    let mut history = vec![ChatMessage::user("find validate")];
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
    assert_eq!(outcome.text, "found it");
    assert_eq!(outcome.rounds, 1);
    assert_eq!(history.len(), 4);
    assert_eq!(history[1].role, session::ollama::llm::Role::Assistant);
    assert_eq!(history[1].tool_calls.len(), 1);
    let call_id = history[1].tool_calls[0].call_id.to_string();
    assert_eq!(history[2].role, session::ollama::llm::Role::Tool);
    assert_eq!(history[2].tool_call_id.as_deref(), Some(call_id.as_str()));
    assert!(history[2].content.contains("\"success\""));
    assert!(history[2].content.contains("auth::validate"));
    let bodies = mock.request_bodies();
    assert_eq!(bodies.len(), 2);
    let second_messages = bodies[1]["messages"].as_array().unwrap();
    assert_eq!(second_messages.len(), 3);
    assert_eq!(
        second_messages[1]["tool_calls"][0]["function"]["name"],
        "search_code"
    );
    assert_eq!(second_messages[2]["tool_call_id"], call_id);
}

#[tokio::test]
async fn g02_phase_scope_violation_blocks_execution() {
    let tracer = test_tracer();
    let mut registry = ToolRegistry::new();
    let calls = register_recording(
        &mut registry,
        RecordingTool::success("edit_file", ToolContent::Empty),
    );
    let dispatcher = Dispatcher::with_defaults(registry, tracer.clone(), false);
    let ctx = fake_ctx(&tracer);
    let call = parsed_call(
        "edit_file",
        json!({"path": "a.rs", "old_text": "x", "new_text": "y"}),
    );
    let outcome = dispatcher.dispatch(&call, Phase::Orient, 1, &ctx);
    assert!(
        matches!(outcome, ToolCallOutcome::PhaseViolation { .. }),
        "got {outcome:?}"
    );
    assert_eq!(outcome.stage_reached(), 0);
    assert_eq!(calls.lock().unwrap().len(), 0, "tool must not execute");
    let message = outcome_to_message(&call, &outcome, Phase::Orient, max_content_chars());
    let value: Value = serde_json::from_str(&message.content).unwrap();
    assert_eq!(value["error_type"], "phase_violation");
    // Sub-phase 3.3: guide phase_violation messages use the
    // uppercase phase label ("ORIENT"), not the Debug name.
    assert!(value["message"].as_str().unwrap().contains("ORIENT"));
    let suggestion = value["suggestion"].as_str().unwrap();
    assert!(suggestion.contains("search_code"));
    assert!(
        !suggestion.contains("edit_file"),
        "suggestion lists only authorized tools: {suggestion}"
    );
}

#[test]
fn g03_missing_required_parameter() {
    let tracer = test_tracer();
    let mut registry = ToolRegistry::new();
    register_recording(
        &mut registry,
        RecordingTool::success("search_code", ToolContent::Empty),
    );
    let dispatcher = Dispatcher::with_defaults(registry, tracer.clone(), false);
    let ctx = fake_ctx(&tracer);
    let call = parsed_call("search_code", json!({}));
    let outcome = dispatcher.dispatch(&call, Phase::Execute, 1, &ctx);
    let ToolCallOutcome::ValidationError { failure, .. } = &outcome else {
        panic!("expected ValidationError, got {outcome:?}");
    };
    assert_eq!(failure.parameter, "query");
    assert_eq!(failure.actual, "missing");
    let message = outcome_to_message(&call, &outcome, Phase::Execute, max_content_chars());
    let value: Value = serde_json::from_str(&message.content).unwrap();
    assert_eq!(value["error_type"], "validation_error");
    assert!(value["schema_reminder"].as_str().unwrap().contains("query"));
}

#[test]
fn g04_wrong_argument_type() {
    let tracer = test_tracer();
    let mut registry = ToolRegistry::new();
    register_recording(
        &mut registry,
        RecordingTool::success("search_code", ToolContent::Empty),
    );
    let dispatcher = Dispatcher::with_defaults(registry, tracer.clone(), false);
    let ctx = fake_ctx(&tracer);
    let call = parsed_call("search_code", json!({"query": "x", "limit": "ten"}));
    let outcome = dispatcher.dispatch(&call, Phase::Execute, 1, &ctx);
    let ToolCallOutcome::ValidationError { failure, .. } = &outcome else {
        panic!("expected ValidationError, got {outcome:?}");
    };
    assert_eq!(failure.parameter, "limit");
    assert_eq!(failure.expected, "integer");
    assert_eq!(failure.actual, "string");
    assert!(
        failure.suggestion.contains("limit"),
        "{}",
        failure.suggestion
    );
}

#[test]
fn g05_enum_violation_lists_valid_values() {
    let tracer = test_tracer();
    let mut registry = ToolRegistry::new();
    register_recording(
        &mut registry,
        RecordingTool::success("search_code", ToolContent::Empty),
    );
    let dispatcher = Dispatcher::with_defaults(registry, tracer.clone(), false);
    let ctx = fake_ctx(&tracer);
    let call = parsed_call("search_code", json!({"query": "x", "scope": "full"}));
    let outcome = dispatcher.dispatch(&call, Phase::Execute, 1, &ctx);
    let ToolCallOutcome::ValidationError { failure, .. } = &outcome else {
        panic!("expected ValidationError, got {outcome:?}");
    };
    assert_eq!(failure.parameter, "scope");
    for valid in ["signatures", "bodies", "files"] {
        assert!(
            failure.expected.contains(valid),
            "expected: {}",
            failure.expected
        );
    }
    assert!(failure.message.contains("full"));
}

#[test]
fn g06_session_cache_hit_skips_execution() {
    let tracer = test_tracer();
    let mut registry = ToolRegistry::new();
    let calls = register_recording(
        &mut registry,
        RecordingTool::success("get_entity", ToolContent::Json(json!({"name": "validate"}))),
    );
    let dispatcher = Dispatcher::with_defaults(registry, tracer.clone(), false);
    let ctx = fake_ctx(&tracer);
    let first = dispatcher.dispatch(
        &parsed_call("get_entity", json!({"name": "validate"})),
        Phase::Execute,
        1,
        &ctx,
    );
    assert!(
        matches!(first, ToolCallOutcome::Success(_)),
        "got {first:?}"
    );
    assert_eq!(first.stage_reached(), 6);
    let second_call = parsed_call("get_entity", json!({"name": "validate"}));
    let second = dispatcher.dispatch(&second_call, Phase::Execute, 1, &ctx);
    let ToolCallOutcome::CacheHit(output) = &second else {
        panic!("expected CacheHit, got {second:?}");
    };
    assert!(output.is_cache_hit);
    assert_eq!(output.stage_reached, 3);
    assert_eq!(output.call_id, second_call.call_id);
    assert_eq!(calls.lock().unwrap().len(), 1, "executed exactly once");
}

#[test]
fn g07_esce_execution_error_fields() {
    let tracer = test_tracer();
    let mut registry = ToolRegistry::new();
    register_recording(
        &mut registry,
        RecordingTool::failing(
            "run_command",
            ToolError::execution("missing_binary: command not found")
                .with_esce_layer(agent_core::types::EsceLayer::Environment),
        ),
    );
    let dispatcher = Dispatcher::new(
        registry,
        Arc::new(session::toolcall::RejectAllGate),
        Arc::new(FakePolicy(true)),
        tracer.clone(),
    );
    let ctx = fake_ctx(&tracer);
    let call = parsed_call("run_command", json!({"command": "missing_binary"}));
    let outcome = dispatcher.dispatch(&call, Phase::Execute, 1, &ctx);
    assert!(
        matches!(outcome, ToolCallOutcome::ExecutionError { .. }),
        "got {outcome:?}"
    );
    let message = outcome_to_message(&call, &outcome, Phase::Execute, max_content_chars());
    let value: Value = serde_json::from_str(&message.content).unwrap();
    assert_eq!(value["error_type"], "execution_error");
    assert_eq!(value["esce_layer"], "E");
    assert_eq!(value["edit_authorized"], false);
}

#[tokio::test]
async fn g08_multi_tool_calls_execute_sequentially_in_order() {
    let two_calls = json!({
        "model": MODEL,
        "message": {"role": "assistant", "content": "", "tool_calls": [
            {"function": {"name": "search_code", "arguments": {"query": "validate token"}}},
            {"function": {"name": "get_entity", "arguments": {"name": "validate"}}}
        ]},
        "done": false,
    })
    .to_string();
    let mock = MockServer::spawn(vec![
        MockAction::Ndjson {
            lines: vec![two_calls, finish_line(MODEL, 20, 8)],
            chunk_delay_ms: 0,
        },
        MockAction::Ndjson {
            lines: vec![text_chunk(MODEL, "both done"), finish_line(MODEL, 30, 5)],
            chunk_delay_ms: 0,
        },
    ])
    .await;
    let order = Arc::new(Mutex::new(Vec::new()));
    let tracer = test_tracer();
    let mut registry = ToolRegistry::new();
    register_recording(
        &mut registry,
        RecordingTool::success("search_code", ToolContent::Json(json!({"results": []})))
            .with_order(order.clone()),
    );
    register_recording(
        &mut registry,
        RecordingTool::success("get_entity", ToolContent::Json(json!({"name": "validate"})))
            .with_order(order.clone()),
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
    let mut history = vec![ChatMessage::user("find and fetch")];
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
    assert_eq!(outcome.text, "both done");
    assert_eq!(outcome.tool_call_count, 2);
    assert_eq!(
        order.lock().unwrap().clone(),
        vec!["search_code".to_string(), "get_entity".to_string()]
    );
    assert_eq!(history.len(), 5);
    assert_eq!(history[1].tool_calls.len(), 2);
    let first_id = history[1].tool_calls[0].call_id.to_string();
    let second_id = history[1].tool_calls[1].call_id.to_string();
    assert_eq!(history[2].tool_call_id.as_deref(), Some(first_id.as_str()));
    assert_eq!(history[3].tool_call_id.as_deref(), Some(second_id.as_str()));
}

#[tokio::test]
async fn g09_round_limit_forces_text_response() {
    let mut actions: Vec<MockAction> = (0..5)
        .map(|i| MockAction::Ndjson {
            lines: vec![
                tool_chunk(MODEL, "search_code", json!({"query": format!("q{i}")})),
                finish_line(MODEL, 10, 5),
            ],
            chunk_delay_ms: 0,
        })
        .collect();
    actions.push(MockAction::Ndjson {
        lines: vec![text_chunk(MODEL, "forced final"), finish_line(MODEL, 10, 5)],
        chunk_delay_ms: 0,
    });
    let mock = MockServer::spawn(actions).await;
    let tracer = test_tracer();
    let mut registry = ToolRegistry::new();
    let calls = register_recording(
        &mut registry,
        RecordingTool::success("search_code", ToolContent::Json(json!({"results": []}))),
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
    let mut history = vec![ChatMessage::user("keep searching")];
    let outcome = run_turn(
        &client,
        &dispatcher,
        &ctx,
        &mut history,
        Phase::Execute,
        1,
        5,
        max_content_chars(),
        None,
    )
    .await
    .unwrap();
    assert_eq!(outcome.rounds, 5);
    assert!(outcome.stopped_by_limit);
    assert_eq!(outcome.text, "forced final");
    assert_eq!(calls.lock().unwrap().len(), 5);
    let bodies = mock.request_bodies();
    assert_eq!(bodies.len(), 6);
    assert!(
        bodies[5].get("tools").is_none(),
        "6th request must omit tools: {}",
        bodies[5]
    );
}

/// Sub-phase 3.10 first-run regression: a model that keeps emitting
/// tool calls even after tools are withheld must degrade to a
/// text-ended turn (stopped_by_limit) instead of erroring the whole
/// session.
#[tokio::test]
async fn g09_tool_calls_after_withheld_degrade_to_text_turn() {
    let tool_call = |content: &str| {
        json!({
            "model": MODEL,
            "message": {"role": "assistant", "content": content, "tool_calls": [
                {"function": {"name": "search_code", "arguments": {"query": "x"}}}
            ]},
            "done": false,
        })
        .to_string()
    };
    let mock = MockServer::spawn(vec![
        MockAction::Ndjson {
            lines: vec![tool_call(""), finish_line(MODEL, 10, 5)],
            chunk_delay_ms: 0,
        },
        MockAction::Ndjson {
            lines: vec![tool_call(""), finish_line(MODEL, 10, 5)],
            chunk_delay_ms: 0,
        },
        // Forced (tools withheld) round: model STILL emits a tool
        // call, but with concluding text alongside it.
        MockAction::Ndjson {
            lines: vec![tool_call("concluding now"), finish_line(MODEL, 10, 5)],
            chunk_delay_ms: 0,
        },
    ])
    .await;
    let tracer = test_tracer();
    let mut registry = ToolRegistry::new();
    register_recording(
        &mut registry,
        RecordingTool::success("search_code", ToolContent::Json(json!({"results": []}))),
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
    let mut history = vec![ChatMessage::user("keep searching")];
    let outcome = run_turn(
        &client,
        &dispatcher,
        &ctx,
        &mut history,
        Phase::Execute,
        1,
        2,
        max_content_chars(),
        None,
    )
    .await
    .unwrap();
    assert!(outcome.stopped_by_limit);
    assert_eq!(outcome.text, "concluding now");
    assert_eq!(outcome.tool_call_count, 2);
}
