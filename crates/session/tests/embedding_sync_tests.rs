#![allow(clippy::unwrap_used, clippy::panic, clippy::expect_used)]
//! Guide tests 14, 17, 18 for the session embedding client
//! (sub-phase 2.6): the population sync point, search/update
//! concurrency, and a semantic integration scenario. Split out of
//! `embedding_cache_tests.rs` to respect the 400-line file rule.

mod embedding_common;

use std::sync::Arc;
use std::time::Duration;

use embedding_common::*;
use session::embedding::EmbeddingClient;

/// T14 — sync point (adapted): with a slow provider, search before
/// population completes exposes only partial progress; after
/// `wait_for_population`, the whole corpus is searchable at coverage
/// 1.0. (`with_provider` starts with total 0, so partial progress is
/// asserted via `valid_count`; production `new()` snapshots totals.)
#[test]
fn t14_population_sync_point() {
    let db = temp_db("t14");
    for i in 0..12 {
        seed_entity(
            &db.conn,
            &format!("e{i}"),
            &format!("func_{i}"),
            "Function",
            &format!("h{i}"),
            i,
        );
    }
    let stub = StubProvider::new("m14", 4).with_sleep(Duration::from_millis(100));
    let client = Arc::new(EmbeddingClient::with_provider(
        Arc::new(stub),
        in_memory_tracer(),
        2,
    ));
    assert!(client.spawn_population(db.db_path.clone()));
    assert!(!client.spawn_population(db.db_path.clone())); // already spawned

    // Population needs ~600 ms (6 batches × 100 ms); we are far from done.
    assert!(client.valid_count() < 12);
    assert!(client.wait_for_population(Duration::from_secs(5)));
    assert_eq!(client.valid_count(), 12);
    assert!(approx(client.coverage(), 1.0));
}

/// T17 — concurrency: searches run on 5 threads while the main thread
/// applies incremental updates; all complete Ok and the post-update
/// state is consistent.
#[test]
fn t17_concurrent_search_and_update() {
    let db = temp_db("t17");
    seed_entity(&db.conn, "e1", "e1func", "Function", "h1", 1);
    seed_embedding(&db.conn, "e1", "m17", &[1.0, 0.0, 0.0, 0.0], "h1");
    for i in 2..11 {
        let id = format!("e{i}");
        seed_entity(
            &db.conn,
            &id,
            &format!("func_{i}"),
            "Function",
            &format!("h{i}"),
            i,
        );
        seed_embedding(
            &db.conn,
            &id,
            "m17",
            &unit(4, usize::try_from(i % 4).unwrap()),
            &format!("h{i}"),
        );
    }
    let stub = StubProvider::new("m17", 4)
        .with_vector("e1func", vec![0.0, 1.0, 0.0, 0.0])
        .with_vector("beta", vec![0.0, 1.0, 0.0, 0.0]);
    let client = refreshed_client(&db, stub, 32);

    let mut handles = Vec::new();
    for _ in 0..5 {
        let shared = Arc::clone(&client);
        handles.push(std::thread::spawn(move || {
            let mut ok = 0usize;
            for _ in 0..20 {
                if shared.search("beta", 5).is_ok() {
                    ok += 1;
                }
                std::thread::yield_now();
            }
            ok
        }));
    }
    for _ in 0..3 {
        client
            .apply_incremental(&db.conn, &["e1".to_string()])
            .unwrap();
    }
    let total_ok: usize = handles.into_iter().map(|h| h.join().unwrap()).sum();
    assert_eq!(total_ok, 100);

    let (results, _) = client.search("beta", 10).unwrap();
    let e1 = results
        .iter()
        .find(|r| r.entity_id == "e1")
        .expect("e1 cached");
    assert!(approx(e1.raw_similarity, 1.0));
    assert_eq!(client.valid_count(), 10);
}

/// T18 — integration (semantic-only; RRF fusion needs the Phase 3
/// BM25 harness): auth-named entities cluster at the query vector and
/// occupy the top 3 of 5.
#[test]
fn t18_semantic_integration() {
    let db = temp_db("t18");
    for (id, name) in [
        ("a1", "auth_login"),
        ("a2", "auth_logout"),
        ("a3", "auth_token"),
    ] {
        seed_entity(&db.conn, id, name, "Function", &format!("h-{id}"), 1);
        seed_embedding(
            &db.conn,
            id,
            "m18",
            &[1.0, 0.0, 0.0, 0.0],
            &format!("h-{id}"),
        );
    }
    for i in 0..7 {
        let id = format!("o{i}");
        seed_entity(
            &db.conn,
            &id,
            &format!("other_{i}"),
            "Function",
            &format!("h-{id}"),
            2,
        );
        seed_embedding(
            &db.conn,
            &id,
            "m18",
            &unit(4, 1 + (i % 3)),
            &format!("h-{id}"),
        );
    }
    let stub = StubProvider::new("m18", 4).with_vector("auth", vec![1.0, 0.0, 0.0, 0.0]);
    let client = refreshed_client(&db, stub, 32);
    let (results, _) = client.search("authentication login", 5).unwrap();
    assert_eq!(results.len(), 5);
    let top3: std::collections::HashSet<&str> =
        results[..3].iter().map(|r| r.entity_id.as_str()).collect();
    assert_eq!(top3, std::collections::HashSet::from(["a1", "a2", "a3"]));
    assert!(approx(results[0].semantic_score, 1.0));
    for w in results.windows(2) {
        assert!(w[0].semantic_score >= w[1].semantic_score);
    }
}
