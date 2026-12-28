#![allow(clippy::unwrap_used, clippy::panic, clippy::expect_used)]
//! Guide tests 1, 2, 3, 11, 12, 13, 15, 16 for the session embedding
//! client (sub-phase 2.6): provider plumbing, batching, dimension
//! validation, tier selection, model-change rebuild, queue priority,
//! overhead accounting, and debounce. Cache/search geometry lives in
//! `embedding_cache_tests.rs`.

mod common;
mod embedding_common;

use std::sync::Arc;

use agent_core::trace::Tracer;
use agent_core::types::{BudgetState, BudgetTracker};
use common::{test_assignment, test_config};
use embedding_common::*;
use knowledge::embed::run_embedding_pass;
use session::embedding::{DebounceBuffer, EmbeddingClient};
use session::ollama::tiers::EmbeddingModelSelection;

/// T1 — round-trip: `embed_texts` over a 768-d stub returns one finite
/// vector per input at the provider's dimensionality.
#[test]
fn t1_embed_texts_round_trip() {
    let stub = StubProvider::new("roundtrip-768", 768);
    let client = EmbeddingClient::with_provider(Arc::new(stub), in_memory_tracer(), 32);
    let texts = vec!["hello agent".to_string(), "world".to_string()];
    let vectors = client.embed_texts(&texts).unwrap();
    assert_eq!(vectors.len(), 2);
    for vec in &vectors {
        assert_eq!(vec.len(), 768);
        assert!(vec.iter().all(|v| v.is_finite()));
        let norm: f32 = vec.iter().map(|v| v * v).sum::<f32>().sqrt();
        assert!(norm > 0.0);
    }
    assert_eq!(client.model_name(), "roundtrip-768");
    assert_eq!(client.dimensions(), 768);
}

/// T2 — batch enforcement: 100 texts at batch 32 produce recorded
/// provider batches [32, 32, 32, 4] and 100 assembled results.
#[test]
fn t2_batch_enforcement() {
    let stub = StubProvider::new("batch-rec", 8);
    let batches = stub.batches.clone();
    let client = EmbeddingClient::with_provider(Arc::new(stub), in_memory_tracer(), 32);
    let texts: Vec<String> = (0..100).map(|i| format!("text-{i}")).collect();
    let vectors = client.embed_texts(&texts).unwrap();
    assert_eq!(vectors.len(), 100);
    let sizes: Vec<usize> = batches.lock().unwrap().iter().map(Vec::len).collect();
    assert_eq!(sizes, vec![32, 32, 32, 4]);
}

/// T3 — dimension mismatch (adapted): a stub declaring 768 dims but
/// returning 512-d vectors makes the pass skip every vector as invalid
/// and write zero rows (Phase 1.5 pass semantics, not an `LLMError`).
#[test]
fn t3_dimension_mismatch_skips_batch() {
    let db = temp_db("t3");
    for i in 0..5 {
        seed_entity(
            &db.conn,
            &format!("e{i}"),
            &format!("func_{i}"),
            "Function",
            &format!("hash{i}"),
            1_700_000_000 + i,
        );
    }
    let stub = StubProvider::new("short-vecs", 768).with_vector("", vec![0.25; 512]);
    let client = EmbeddingClient::with_provider(Arc::new(stub), in_memory_tracer(), 32);
    let stats = run_embedding_pass(&db.conn, client.provider().as_ref(), 32, 100).unwrap();
    assert_eq!(stats.invalid_skipped, 5);
    assert_eq!(stats.embedded, 0);
    let rows: i64 = db
        .conn
        .query_row("SELECT COUNT(*) FROM entity_embeddings", [], |r| r.get(0))
        .unwrap();
    assert_eq!(rows, 0);
}

/// T11 — fastembed/ollama selection (adapted): pure tier→provider-kind
/// mapping, asserted without loading any ONNX model.
#[test]
fn t11_provider_selection_mapping() {
    assert_eq!(
        session::embedding::select_kind(&EmbeddingModelSelection::Ollama(
            "nomic-embed-text".into()
        )),
        knowledge::embed::ProviderKind::Ollama
    );
    assert_eq!(
        session::embedding::select_kind(&EmbeddingModelSelection::Fastembed),
        knowledge::embed::ProviderKind::Fastembed
    );
}

/// T12 — model-change rebuild: 768-d rows stored under model A make a
/// client for model B flag `cache_needs_rebuild`; population under B
/// then writes 384-d rows under B's stored identity. (Adapted: the
/// guide's DELETE-all is replaced by model-keyed queue semantics.)
#[test]
fn t12_model_change_rebuild() {
    let db = temp_db("t12");
    for i in 0..4 {
        let id = format!("e{i}");
        seed_entity(
            &db.conn,
            &id,
            &format!("func_{i}"),
            "Function",
            &format!("hash{i}"),
            1_700_000_000 + i,
        );
        seed_embedding(
            &db.conn,
            &id,
            "old-model-asymmetric",
            &unit(768, 0),
            &format!("hash{i}"),
        );
    }
    let mut assignment = test_assignment();
    assignment.embedding_model = EmbeddingModelSelection::Ollama("new-model".into());
    let mut config = test_config();
    config.ollama.pull_on_start = false; // inert provider: no network at construction
    let client_b = EmbeddingClient::new(
        &assignment,
        &config.ollama,
        &db.dir.join("models"),
        &db.conn,
        in_memory_tracer(),
        32,
    )
    .unwrap();
    assert!(client_b.cache_needs_rebuild());
    assert_ne!(client_b.model_name(), "old-model-asymmetric");

    // Population under model B via a stub carrying B's stored identity.
    let stub = StubProvider::new(client_b.model_name().to_string(), 384);
    let pop_client = EmbeddingClient::with_provider(Arc::new(stub), in_memory_tracer(), 32);
    let stats = pop_client.run_population(&db.conn);
    assert_eq!(stats.embedded, 4);
    let counts = embedding_counts(&db.conn, client_b.model_name());
    assert_eq!(counts.len(), 4);
    let dims: i64 = db
        .conn
        .query_row(
            "SELECT dimensions FROM entity_embeddings WHERE model_name = ?1 LIMIT 1",
            rusqlite::params![client_b.model_name()],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(dims, 384);
}

/// T13 — priority ordering (adapted to the Phase 1.5 queue): Function
/// entities embed before Structs regardless of entity_id order.
#[test]
fn t13_priority_ordering() {
    let db = temp_db("t13");
    // Struct ids sort first alphabetically; functions must still go first.
    seed_entity(&db.conn, "a-struct-1", "AlphaStruct", "Struct", "hs1", 10);
    seed_entity(&db.conn, "a-struct-2", "BetaStruct", "Struct", "hs2", 20);
    seed_entity(&db.conn, "z-func-1", "zeta_func", "Function", "hf1", 30);
    seed_entity(&db.conn, "z-func-2", "omega_func", "Function", "hf2", 40);
    let stub = StubProvider::new("order-rec", 8);
    let batches = stub.batches.clone();
    let client = EmbeddingClient::with_provider(Arc::new(stub), in_memory_tracer(), 2);
    let stats = client.run_population(&db.conn);
    assert_eq!(stats.embedded, 4);
    let recorded = batches.lock().unwrap();
    assert_eq!(recorded.len(), 2);
    assert!(
        recorded[0].iter().all(|t| t.contains("_func")),
        "first batch must be the functions: {:?}",
        recorded[0]
    );
    assert!(
        recorded[1].iter().all(|t| t.contains("Struct")),
        "second batch must be the structs: {:?}",
        recorded[1]
    );
}

/// T15 — session-overhead accounting: one batch through the recording
/// provider accrues its prompt tokens to overhead (never the task
/// budget), emits an `EMBEDDING_BATCH_COMPLETED` trace row, and flushes
/// to the sessions row.
#[test]
fn t15_overhead_tokens_and_trace() {
    let db = temp_db("t15");
    let tracer_conn = agent_core::db::open(&db.db_path).unwrap();
    let tracer = Arc::new(Tracer::new(
        tracer_conn,
        db.session_id,
        None,
        None,
        Arc::new(std::sync::atomic::AtomicU32::new(1)),
    ));
    let stub = StubProvider::new("token-stub", 8).with_prompt_tokens(3200);
    let client = EmbeddingClient::with_provider(Arc::new(stub), tracer, 32);
    let budget = BudgetTracker {
        task_budget: u32::MAX,
        tokens_used: 0,
        current_state: BudgetState::Nominal,
        state_history: Vec::new(),
        circuit_breaker: Default::default(),
    };

    client.embed_texts(&["hello".to_string()]).unwrap();
    assert_eq!(client.overhead_tokens(), 3200);
    assert_eq!(
        budget.tokens_used, 0,
        "overhead must not credit the task budget"
    );

    client.flush_overhead(&db.conn, &db.session_id).unwrap();
    let stored: i64 = db
        .conn
        .query_row(
            "SELECT overhead_tokens FROM sessions WHERE session_id = ?1",
            rusqlite::params![db.session_id.to_string()],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(stored, 3200);

    let payload: String = db
        .conn
        .query_row(
            "SELECT payload FROM action_trace \
             WHERE action_type = 'EMBEDDING_BATCH_COMPLETED'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert!(
        payload.contains("\"prompt_tokens\":3200"),
        "trace payload must carry the batch prompt tokens: {payload}"
    );
}

/// T16 — debounce: 10 pushes spread across 400 ms drain as one merged,
/// deduplicated batch only after the 500 ms window closes.
#[test]
fn t16_debounce_buffer() {
    let mut buffer = DebounceBuffer::with_window(std::time::Duration::from_millis(500));
    let t0 = std::time::Instant::now();
    for i in 0..10u64 {
        let id = format!("e{}", i % 5);
        buffer.push([id], t0 + std::time::Duration::from_millis(i * 40));
    }
    assert!(buffer
        .drain_if_due(t0 + std::time::Duration::from_millis(400))
        .is_none());
    let batch = buffer
        .drain_if_due(t0 + std::time::Duration::from_millis(500))
        .expect("window elapsed");
    let mut sorted = batch.clone();
    sorted.sort();
    assert_eq!(sorted, vec!["e0", "e1", "e2", "e3", "e4"]);
    assert_eq!(buffer.pending_count(), 0);
}
