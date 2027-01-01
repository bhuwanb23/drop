#![allow(clippy::unwrap_used, clippy::panic, clippy::expect_used)]
//! Guide tests 1, 2, 3, 5, 8, 9, 14, 15 for the LLMClient wrapper
//! (sub-phase 2.3) against the scripted mock Ollama server.

mod common;

use std::sync::atomic::AtomicU32;
use std::sync::Arc;

use agent_core::trace::{create_session, Tracer};
use agent_core::types::Phase;
use common::*;
use serde_json::json;
use session::ollama::llm::{
    ChatMessage, DoneReason, LLMError, ModelRequest, ParamType, TokenSinks, ToolDefinition,
    ToolParam, ToolParameters,
};
use uuid::Uuid;

const MODEL: &str = "test-model-t3:latest";

#[tokio::test]
async fn g01_basic_stream_counts_and_text() {
    let mock = MockServer::spawn(vec![MockAction::Ndjson {
        lines: vec![
            text_chunk(MODEL, "Hello"),
            text_chunk(MODEL, " world"),
            finish_line(MODEL, 10, 5),
        ],
        chunk_delay_ms: 5,
    }])
    .await;
    let client = build_client(
        mock.addr(),
        "0.4.1",
        &test_config(),
        test_budget(100000),
        test_tracer(),
        TokenSinks::default(),
    );
    let request = simple_request(Phase::Execute, "hi");
    let request_id = request.request_id;
    let response = client.call_complete(request).await.unwrap();
    assert_eq!(response.text_content, "Hello world");
    assert_eq!(response.prompt_tokens, 10);
    assert_eq!(response.completion_tokens, 5);
    assert_eq!(response.total_tokens, 15);
    assert_eq!(response.done_reason, DoneReason::Stop);
    assert_eq!(response.model_name, MODEL);
    assert_eq!(response.request_id, request_id);
    assert_eq!(response.retry_count, 0);
    assert!(
        response.stream_duration_ms >= 10,
        "duration {:?}",
        response.stream_duration_ms
    );
    assert!(response.tool_calls.is_empty());
}

#[tokio::test]
async fn g02_single_tool_call() {
    let mock = MockServer::spawn(vec![MockAction::Ndjson {
        lines: vec![
            tool_chunk(MODEL, "read_file", json!({"path": "a.rs"})),
            finish_line(MODEL, 20, 8),
        ],
        chunk_delay_ms: 0,
    }])
    .await;
    let client = build_client(
        mock.addr(),
        "0.4.1",
        &test_config(),
        test_budget(100000),
        test_tracer(),
        TokenSinks::default(),
    );
    let tools = vec![ToolDefinition::new(
        "read_file",
        "Read a file",
        ToolParameters::new(
            vec![ToolParam::new("path", ParamType::String, "file path")
                .with_enum(vec!["a.rs".to_string()])],
            vec!["path".to_string()],
        ),
    )];
    let request = simple_request(Phase::Execute, "read a.rs").with_tools(tools);
    let response = client.call_complete(request).await.unwrap();
    assert_eq!(response.tool_calls.len(), 1);
    let call = &response.tool_calls[0];
    assert_eq!(call.tool_name, "read_file");
    assert_eq!(call.arguments["path"], "a.rs");
    assert_ne!(call.call_id, Uuid::nil());
    assert_eq!(call.call_id.to_string().len(), 36);
    assert!(response.text_content.is_empty());
    assert_eq!(response.done_reason, DoneReason::ToolCall);
    let bodies = mock.request_bodies();
    assert_eq!(bodies[0]["tools"][0]["type"], "function");
    assert_eq!(bodies[0]["tools"][0]["function"]["name"], "read_file");
}

#[tokio::test]
async fn g03_multiple_tool_calls_distinct_ids() {
    let two_calls = json!({
        "model": MODEL,
        "message": {"role": "assistant", "content": "", "tool_calls": [
            {"function": {"name": "read_file", "arguments": {"path": "a.rs"}}},
            {"function": {"name": "write_file", "arguments": {"path": "b.rs", "content": "x"}}}
        ]},
        "done": false,
    })
    .to_string();
    let mock = MockServer::spawn(vec![MockAction::Ndjson {
        lines: vec![two_calls, finish_line(MODEL, 30, 12)],
        chunk_delay_ms: 0,
    }])
    .await;
    let client = build_client(
        mock.addr(),
        "0.4.1",
        &test_config(),
        test_budget(100000),
        test_tracer(),
        TokenSinks::default(),
    );
    let response = client
        .call_complete(simple_request(Phase::Execute, "do both"))
        .await
        .unwrap();
    assert_eq!(response.tool_calls.len(), 2);
    assert_eq!(response.tool_calls[0].tool_name, "read_file");
    assert_eq!(response.tool_calls[1].tool_name, "write_file");
    assert_ne!(
        response.tool_calls[0].call_id,
        response.tool_calls[1].call_id
    );
}

#[tokio::test]
async fn g05_http_400_fatal_no_retry() {
    let mock = MockServer::spawn(vec![MockAction::HttpStatus {
        status: 400,
        body: "bad request".to_string(),
    }])
    .await;
    let client = build_client(
        mock.addr(),
        "0.4.1",
        &test_config(),
        test_budget(100000),
        test_tracer(),
        TokenSinks::default(),
    );
    let err = client
        .call_complete(simple_request(Phase::Execute, "hi"))
        .await
        .unwrap_err();
    assert!(
        matches!(
            err,
            LLMError::Http {
                status_code: 400,
                ..
            }
        ),
        "expected Http 400, got {err:?}"
    );
    assert_eq!(mock.recorded().len(), 1, "400 must not be retried");
}

#[tokio::test]
async fn g08_context_overflow_no_http() {
    let mock = MockServer::spawn(vec![MockAction::Ndjson {
        lines: vec![finish_line(MODEL, 1, 1)],
        chunk_delay_ms: 0,
    }])
    .await;
    let client = build_client(
        mock.addr(),
        "0.4.1",
        &test_config(),
        test_budget(100000),
        test_tracer(),
        TokenSinks::default(),
    );
    let mut request = ModelRequest::new(Phase::Execute, vec![ChatMessage::user("x".repeat(300))]);
    request.context_window = Some(10);
    let err = client.call_complete(request).await.unwrap_err();
    assert!(
        matches!(
            err,
            LLMError::ContextOverflow {
                tokens_estimated: 100,
                context_window: 10
            }
        ),
        "expected ContextOverflow 100/10, got {err:?}"
    );
    assert_eq!(
        mock.recorded().len(),
        0,
        "overflow must not hit the network"
    );
}

#[tokio::test]
async fn g09_phase_routing_by_request_body() {
    let mock = MockServer::spawn(vec![MockAction::Ndjson {
        lines: vec![text_chunk(MODEL, "ok"), finish_line(MODEL, 3, 2)],
        chunk_delay_ms: 0,
    }])
    .await;
    let client = build_client(
        mock.addr(),
        "0.4.1",
        &test_config(),
        test_budget(100000),
        test_tracer(),
        TokenSinks::default(),
    );
    for phase in [Phase::Orient, Phase::Plan, Phase::Execute] {
        client
            .call_complete(simple_request(phase, "hi"))
            .await
            .unwrap();
    }
    let bodies = mock.request_bodies();
    assert_eq!(bodies.len(), 3);
    assert_eq!(bodies[0]["model"], "test-model-t1:latest");
    assert_eq!(bodies[1]["model"], "test-model-t2:latest");
    // 4.4: EXECUTE normally routes Tier 2 (EGCE preview); Tier 3 is
    // reached only via the retry rule's per-turn escalation override.
    assert_eq!(bodies[2]["model"], "test-model-t2:latest");
    for (index, expected) in [(0usize, 0.7f64), (1, 0.5), (2, 0.3)] {
        let actual = bodies[index]["options"]["temperature"].as_f64().unwrap();
        assert!(
            (actual - expected).abs() < 0.001,
            "phase {index} temperature {actual} != {expected}"
        );
    }
    assert_eq!(bodies[2]["stream"], true);
}

#[tokio::test]
async fn g14_malformed_line_is_fatal() {
    let mock = MockServer::spawn(vec![MockAction::Ndjson {
        lines: vec!["this is not json".to_string(), finish_line(MODEL, 1, 1)],
        chunk_delay_ms: 0,
    }])
    .await;
    let client = build_client(
        mock.addr(),
        "0.4.1",
        &test_config(),
        test_budget(100000),
        test_tracer(),
        TokenSinks::default(),
    );
    let err = client
        .call_complete(simple_request(Phase::Execute, "hi"))
        .await
        .unwrap_err();
    assert!(
        matches!(err, LLMError::MalformedStream { position: 0, .. }),
        "expected MalformedStream at 0, got {err:?}"
    );
    assert_eq!(
        mock.recorded().len(),
        1,
        "malformed stream must not be retried"
    );
}

#[tokio::test]
async fn g15_started_completed_trace_pair() {
    let dir = std::env::temp_dir().join(format!("agent-llm-g15-{}", Uuid::new_v4()));
    let db_path = dir.join("agent.db");
    let conn = agent_core::db::open(&db_path).unwrap();
    let config = test_config();
    let session = create_session(&conn, "g15 task", &dir, &config).unwrap();
    let tracer = Arc::new(Tracer::new(
        conn,
        session.session_id,
        None,
        None,
        Arc::new(AtomicU32::new(1)),
    ));
    let mock = MockServer::spawn(vec![MockAction::Ndjson {
        lines: vec![text_chunk(MODEL, "traced"), finish_line(MODEL, 7, 3)],
        chunk_delay_ms: 0,
    }])
    .await;
    let client = build_client(
        mock.addr(),
        "0.4.1",
        &config,
        test_budget(100000),
        tracer.clone(),
        TokenSinks::default(),
    );
    let request = simple_request(Phase::Execute, "hi");
    let request_id = request.request_id.to_string();
    client.call_complete(request).await.unwrap();
    drop(client);
    drop(tracer);

    let query_conn = rusqlite::Connection::open(&db_path).unwrap();
    let mut stmt = query_conn
        .prepare(
            "SELECT action_type, payload FROM action_trace \
             WHERE action_type IN ('MODEL_CALL_STARTED', 'MODEL_CALL_COMPLETED') \
             ORDER BY sequence_number",
        )
        .unwrap();
    let rows: Vec<(String, String)> = stmt
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .unwrap()
        .map(|r| r.unwrap())
        .collect();
    assert_eq!(
        rows.len(),
        2,
        "expected Started+Completed pair, got {rows:?}"
    );
    assert_eq!(rows[0].0, "MODEL_CALL_STARTED");
    assert_eq!(rows[1].0, "MODEL_CALL_COMPLETED");
    for (_, payload) in &rows {
        let value: serde_json::Value = serde_json::from_str(payload).unwrap();
        assert_eq!(value["request_id"], request_id);
    }
    let _ = std::fs::remove_dir_all(&dir);
}
