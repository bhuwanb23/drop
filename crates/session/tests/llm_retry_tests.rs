#![allow(clippy::unwrap_used, clippy::panic, clippy::expect_used)]
//! Guide tests 4, 6, 7, 10, 11, 12, 13, 16 for the LLMClient wrapper
//! (sub-phase 2.3): retry/backoff behavior, token forwarding, budget
//! accounting, embedding routes, and concurrency.
//!
//! Documented bound adaptations vs the guide: G7 asserts gaps within
//! ±35% of base×1/×2/×4 at a 400ms base (guide windows scaled); G16
//! asserts pool accepts ≤ 5 (concurrent pool opens are inherent).

mod common;

use std::time::Instant;

use agent_core::types::{BudgetState, Phase};
use common::*;
use serde_json::json;
use session::ollama::llm::{LLMError, ModelChunk, TokenSinks};
use tokio::sync::mpsc;

const MODEL: &str = "test-model-t3:latest";

fn ok_action() -> MockAction {
    MockAction::Ndjson {
        lines: vec![text_chunk(MODEL, "ok"), finish_line(MODEL, 10, 5)],
        chunk_delay_ms: 0,
    }
}

fn drain(rx: &mut mpsc::Receiver<String>) -> Vec<String> {
    let mut out = Vec::new();
    while let Ok(message) = rx.try_recv() {
        out.push(message);
    }
    out
}

#[tokio::test]
async fn g04_drop_then_succeed_retries_once() {
    let mock = MockServer::spawn(vec![MockAction::Drop, ok_action()]).await;
    let mut config = test_config();
    config.ollama.retry_base_delay_ms = 100;
    let (log_tx, mut log_rx) = mpsc::channel(16);
    let client = build_client(
        mock.addr(),
        "0.4.1",
        &config,
        test_budget(100000),
        test_tracer(),
        TokenSinks {
            tokens: None,
            logs: Some(log_tx),
        },
    );
    let response = client
        .call_complete(simple_request(Phase::Execute, "hi"))
        .await
        .unwrap();
    assert_eq!(response.retry_count, 1);
    assert_eq!(response.text_content, "ok");
    assert_eq!(mock.recorded().len(), 2);
    let logs = drain(&mut log_rx);
    assert!(
        logs.iter()
            .any(|m| m.contains("retrying in") && m.contains("attempt 1/3")),
        "expected retry notice, got {logs:?}"
    );
}

#[tokio::test]
async fn g06_retries_exhausted_after_three_retries() {
    let mock = MockServer::spawn(vec![MockAction::Drop]).await;
    let mut config = test_config();
    config.ollama.retry_base_delay_ms = 100;
    let (log_tx, mut log_rx) = mpsc::channel(16);
    let client = build_client(
        mock.addr(),
        "0.4.1",
        &config,
        test_budget(100000),
        test_tracer(),
        TokenSinks {
            tokens: None,
            logs: Some(log_tx),
        },
    );
    let err = client
        .call_complete(simple_request(Phase::Execute, "hi"))
        .await
        .unwrap_err();
    assert!(
        matches!(err, LLMError::RetriesExhausted { attempts: 3, .. }),
        "expected RetriesExhausted{{attempts:3}}, got {err:?}"
    );
    assert_eq!(mock.recorded().len(), 4, "1 initial + 3 retries");
    assert_eq!(mock.accept_times().len(), 4);
    let logs = drain(&mut log_rx);
    assert_eq!(
        logs.iter().filter(|m| m.contains("retrying in")).count(),
        3,
        "logs: {logs:?}"
    );
    assert!(
        logs.iter().any(|m| m.contains("giving up")),
        "expected giving-up notice, got {logs:?}"
    );
}

#[tokio::test]
async fn g07_backoff_gaps_follow_truncated_exponential() {
    let mock = MockServer::spawn(vec![
        MockAction::Drop,
        MockAction::Drop,
        MockAction::Drop,
        ok_action(),
    ])
    .await;
    let mut config = test_config();
    config.ollama.retry_base_delay_ms = 400;
    let client = build_client(
        mock.addr(),
        "0.4.1",
        &config,
        test_budget(100000),
        test_tracer(),
        TokenSinks::default(),
    );
    let response = client
        .call_complete(simple_request(Phase::Execute, "hi"))
        .await
        .unwrap();
    assert_eq!(response.retry_count, 3);
    let accepts = mock.accept_times();
    assert_eq!(accepts.len(), 4, "one connection per attempt");
    for (gap_index, expected_ms) in [(0usize, 400.0f64), (1, 800.0), (2, 1600.0)] {
        let gap = accepts[gap_index + 1]
            .duration_since(accepts[gap_index])
            .as_millis() as f64;
        let ratio = gap / expected_ms;
        assert!(
            (0.65..=1.35).contains(&ratio),
            "gap {}: {gap}ms vs expected {expected_ms}ms (ratio {ratio:.2})",
            gap_index + 1
        );
    }
}

#[tokio::test]
async fn g10_token_forwarding_grouped_before_done() {
    let mut lines: Vec<String> = (0..20)
        .map(|i| text_chunk(MODEL, &format!("w{i} ")))
        .collect();
    lines.push(finish_line(MODEL, 40, 20));
    let mock = MockServer::spawn(vec![MockAction::Ndjson {
        lines,
        chunk_delay_ms: 80,
    }])
    .await;
    let (token_tx, mut token_rx) = mpsc::channel(64);
    let client = build_client(
        mock.addr(),
        "0.4.1",
        &test_config(),
        test_budget(100000),
        test_tracer(),
        TokenSinks {
            tokens: Some(token_tx),
            logs: None,
        },
    );
    let mut stream = client
        .call_streaming(simple_request(Phase::Execute, "count"))
        .unwrap();
    let mut first_sink_at: Option<Instant> = None;
    let mut done_at: Option<Instant> = None;
    let mut sink_text = String::new();
    while let Some(chunk) = stream.next_chunk().await {
        if first_sink_at.is_none() {
            if let Ok(message) = token_rx.try_recv() {
                first_sink_at = Some(Instant::now());
                sink_text.push_str(&message);
            }
        }
        if matches!(chunk.unwrap(), ModelChunk::Done) {
            done_at = Some(Instant::now());
            break;
        }
    }
    for message in drain(&mut token_rx) {
        sink_text.push_str(&message);
    }
    let expected: String = (0..20).map(|i| format!("w{i} ")).collect();
    assert_eq!(sink_text, expected);
    let first = first_sink_at.expect("token sink received grouped text");
    let done = done_at.expect("Done chunk received");
    assert!(first < done, "first forwarded text must precede Done");
    let response = stream.finish().await.unwrap();
    assert_eq!(response.text_content, expected);
}

#[tokio::test]
async fn g11_budget_credited_and_stays_nominal() {
    let mock = MockServer::spawn(vec![MockAction::Ndjson {
        lines: vec![text_chunk(MODEL, "ok"), finish_line(MODEL, 1000, 500)],
        chunk_delay_ms: 0,
    }])
    .await;
    let budget = test_budget(10000);
    let client = build_client(
        mock.addr(),
        "0.4.1",
        &test_config(),
        budget.clone(),
        test_tracer(),
        TokenSinks::default(),
    );
    let response = client
        .call_complete(simple_request(Phase::Execute, "hi"))
        .await
        .unwrap();
    assert_eq!(response.total_tokens, 1500);
    let snapshot = budget.lock().unwrap();
    assert_eq!(snapshot.tokens_used, 1500);
    assert_eq!(snapshot.current_state, BudgetState::Nominal);
}

#[tokio::test]
async fn g12_embed_new_api_batch_and_budget_credit() {
    let body = json!({
        "embeddings": [vec![0.5f32; 768], vec![0.5f32; 768]],
        "prompt_eval_count": 42,
    })
    .to_string();
    let mock = MockServer::spawn(vec![MockAction::Ndjson {
        lines: vec![body],
        chunk_delay_ms: 0,
    }])
    .await;
    let budget = test_budget(100000);
    let client = build_client(
        mock.addr(),
        "0.4.1",
        &test_config(),
        budget.clone(),
        test_tracer(),
        TokenSinks::default(),
    );
    let inputs = vec!["hello".to_string(), "world".to_string()];
    let vectors = client.call_embedding(&inputs).await.unwrap();
    assert_eq!(vectors.len(), 2);
    assert_eq!(vectors[0].len(), 768);
    assert_eq!(vectors[1].len(), 768);
    assert_eq!(budget.lock().unwrap().tokens_used, 42);
    let recorded = mock.recorded();
    assert_eq!(recorded.len(), 1);
    assert_eq!(recorded[0].path, "/api/embed");
    let sent: serde_json::Value = serde_json::from_str(&recorded[0].body).unwrap();
    assert_eq!(sent["input"].as_array().unwrap().len(), 2);
}

#[tokio::test]
async fn g13_embed_legacy_per_input_endpoint() {
    let legacy = |fill: f32| json!({"embedding": vec![fill; 4]}).to_string();
    let mock = MockServer::spawn(vec![
        MockAction::Ndjson {
            lines: vec![legacy(0.1)],
            chunk_delay_ms: 0,
        },
        MockAction::Ndjson {
            lines: vec![legacy(0.2)],
            chunk_delay_ms: 0,
        },
    ])
    .await;
    let client = build_client(
        mock.addr(),
        "0.2.0",
        &test_config(),
        test_budget(100000),
        test_tracer(),
        TokenSinks::default(),
    );
    let inputs = vec!["hello".to_string(), "world".to_string()];
    let vectors = client.call_embedding(&inputs).await.unwrap();
    assert_eq!(vectors.len(), 2);
    assert_eq!(vectors[0].len(), 4);
    assert_eq!(vectors[1].len(), 4);
    let recorded = mock.recorded();
    assert_eq!(recorded.len(), 2);
    for request in &recorded {
        assert_eq!(request.path, "/api/embeddings");
        let sent: serde_json::Value = serde_json::from_str(&request.body).unwrap();
        assert!(
            sent["prompt"].is_string(),
            "legacy body needs prompt: {sent}"
        );
        assert!(
            sent.get("input").is_none(),
            "legacy body must not batch: {sent}"
        );
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn g16_concurrent_calls_share_one_client() {
    let mock = MockServer::spawn(vec![ok_action()]).await;
    let client = build_client(
        mock.addr(),
        "0.4.1",
        &test_config(),
        test_budget(1000000),
        test_tracer(),
        TokenSinks::default(),
    );
    let mut handles = Vec::new();
    let mut expected_ids = Vec::new();
    for i in 0..5 {
        let request = simple_request(Phase::Execute, &format!("task {i}"));
        expected_ids.push(request.request_id);
        let shared = client.clone();
        handles.push(tokio::spawn(
            async move { shared.call_complete(request).await },
        ));
    }
    let mut seen_ids = Vec::new();
    for handle in handles {
        let response = handle.await.unwrap().unwrap();
        assert_eq!(response.text_content, "ok");
        seen_ids.push(response.request_id);
    }
    for id in &expected_ids {
        assert!(seen_ids.contains(id), "missing response for {id}");
    }
    assert_eq!(mock.recorded().len(), 5);
    let accepts = mock.accept_times().len();
    assert!(accepts <= 5, "pool accepts {accepts} > 5");
}
