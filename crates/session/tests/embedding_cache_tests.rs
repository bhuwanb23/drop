#![allow(clippy::unwrap_used, clippy::panic, clippy::expect_used)]
//! Guide tests 4–10 for the session embedding client (sub-phase 2.6):
//! cache population, cosine geometry, normalization, top-K, and
//! incremental updates (add/delete/compaction). Provider plumbing
//! lives in `embedding_tests.rs`; the population sync point,
//! concurrency, and integration tests live in
//! `embedding_sync_tests.rs`.

mod embedding_common;

use embedding_common::*;

/// T4 — cache population: 50 seeded embedding rows load into the
/// searcher; `valid_count` agrees and search returns real hits.
#[test]
fn t4_cache_population() {
    let db = temp_db("t4");
    for i in 0..50 {
        let id = format!("e{i}");
        seed_entity(
            &db.conn,
            &id,
            &format!("func_{i}"),
            "Function",
            &format!("h{i}"),
            100 + i,
        );
        seed_embedding(
            &db.conn,
            &id,
            "m4",
            &unit(8, usize::try_from(i % 8).unwrap()),
            &format!("h{i}"),
        );
    }
    let client = refreshed_client(&db, StubProvider::new("m4", 8), 32);
    assert_eq!(client.valid_count(), 50);
    let (results, _) = client.search("anything", 5).unwrap();
    assert_eq!(results.len(), 5);
    assert!(results[0].semantic_score > 0.0);
    for hit in &results {
        assert!(hit.entity_id.starts_with('e'));
    }
}

/// T5 — dot-product geometry: north / north-east / south rows against
/// a north query score ≈ 1.0 / ≈0.707 / 0.0 in that order.
#[test]
fn t5_dot_product_geometry() {
    let db = temp_db("t5");
    let s = std::f32::consts::FRAC_1_SQRT_2;
    seed_entity(&db.conn, "n1", "north_one", "Function", "h1", 1);
    seed_entity(&db.conn, "n2", "north_east", "Function", "h2", 2);
    seed_entity(&db.conn, "n3", "south", "Function", "h3", 3);
    seed_embedding(&db.conn, "n1", "m5", &[1.0, 0.0, 0.0], "h1");
    seed_embedding(&db.conn, "n2", "m5", &[s, s, 0.0], "h2");
    seed_embedding(&db.conn, "n3", "m5", &[0.0, -1.0, 0.0], "h3");
    let stub = StubProvider::new("m5", 3).with_vector("north", vec![1.0, 0.0, 0.0]);
    let client = refreshed_client(&db, stub, 32);
    let (results, _) = client.search("north", 10).unwrap();
    assert_eq!(results.len(), 3);
    assert_eq!(results[0].entity_id, "n1");
    assert_eq!(results[1].entity_id, "n2");
    assert_eq!(results[2].entity_id, "n3");
    assert!(approx(results[0].raw_similarity, 1.0));
    assert!(approx(results[1].raw_similarity, s));
    assert!(approx(results[2].raw_similarity, 0.0));
    assert!(approx(results[0].semantic_score, 1.0));
    assert!(approx(results[1].semantic_score, s));
    assert!(approx(results[2].semantic_score, 0.0));
}

/// T6 — normalization: raw similarities 0.8 / 0.5 / −0.2 map to
/// semantic scores 1.0 / 0.625 / 0.0.
#[test]
fn t6_score_normalization() {
    let db = temp_db("t6");
    seed_entity(&db.conn, "a", "alpha", "Function", "ha", 1);
    seed_entity(&db.conn, "b", "beta", "Function", "hb", 2);
    seed_entity(&db.conn, "c", "gamma", "Function", "hc", 3);
    seed_embedding(&db.conn, "a", "m6", &[0.8, 0.6], "ha");
    seed_embedding(&db.conn, "b", "m6", &[0.5, 0.866_025_4], "hb");
    seed_embedding(&db.conn, "c", "m6", &[-0.2, 0.979_795_9], "hc");
    let stub = StubProvider::new("m6", 2).with_vector("q", vec![1.0, 0.0]);
    let client = refreshed_client(&db, stub, 32);
    let (results, _) = client.search("q", 10).unwrap();
    assert_eq!(results.len(), 3);
    assert!(approx(results[0].raw_similarity, 0.8));
    assert!(approx(results[1].raw_similarity, 0.5));
    assert!(approx(results[2].raw_similarity, -0.2));
    assert!(approx(results[0].semantic_score, 1.0));
    assert!(approx(results[1].semantic_score, 0.625));
    assert!(approx(results[2].semantic_score, 0.0));
}

/// T7 — top-K: 100 entities at angles 0°…99° from the query; K=10
/// returns exactly e0…e9 in descending score order.
#[test]
fn t7_top_k() {
    let db = temp_db("t7");
    for i in 0..100i64 {
        let id = format!("e{i}");
        let theta = (i as f32).to_radians();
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
            "m7",
            &[theta.cos(), theta.sin()],
            &format!("h{i}"),
        );
    }
    let stub = StubProvider::new("m7", 2).with_vector("q", vec![1.0, 0.0]);
    let client = refreshed_client(&db, stub, 32);
    let (results, _) = client.search("q", 10).unwrap();
    assert_eq!(results.len(), 10);
    for (rank, hit) in results.iter().enumerate() {
        assert_eq!(hit.entity_id, format!("e{rank}"));
        if rank > 0 {
            assert!(results[rank - 1].semantic_score >= hit.semantic_score);
        }
    }
    assert!(approx(results[0].semantic_score, 1.0));
}

/// T8 — incremental update: changing an entity's body hash and applying
/// the update re-embeds it; search then reflects the new direction.
#[test]
fn t8_incremental_update() {
    let db = temp_db("t8");
    seed_entity(&db.conn, "x1", "x1func", "Function", "hx", 1);
    seed_entity(&db.conn, "y1", "y1func", "Function", "hy", 2);
    seed_entity(&db.conn, "z1", "z1func", "Function", "hz", 3);
    seed_embedding(&db.conn, "x1", "m8", &[1.0, 0.0], "hx");
    seed_embedding(&db.conn, "y1", "m8", &[1.0, 0.0], "hy");
    seed_embedding(&db.conn, "z1", "m8", &[0.0, 1.0], "hz");
    let stub = StubProvider::new("m8", 2)
        .with_vector("x1func", vec![0.0, 1.0])
        .with_vector("alpha", vec![1.0, 0.0])
        .with_vector("beta", vec![0.0, 1.0]);
    let client = refreshed_client(&db, stub, 32);

    let (before, _) = client.search("alpha", 10).unwrap();
    let x_before = before.iter().find(|r| r.entity_id == "x1").unwrap();
    assert!(approx(x_before.raw_similarity, 1.0));

    db.conn
        .execute(
            "UPDATE code_entities SET body_hash = 'hx2' WHERE entity_id = 'x1'",
            [],
        )
        .unwrap();
    let stats = client
        .apply_incremental(&db.conn, &["x1".to_string()])
        .unwrap();
    assert_eq!(stats.embedded, 1);
    assert_eq!(client.valid_count(), 3);

    let (after_alpha, _) = client.search("alpha", 10).unwrap();
    let x_after = after_alpha
        .iter()
        .find(|r| r.entity_id == "x1")
        .expect("x1 still cached");
    assert!(approx(x_after.raw_similarity, 0.0));

    let (after_beta, _) = client.search("beta", 10).unwrap();
    let x_beta = after_beta.iter().find(|r| r.entity_id == "x1").unwrap();
    assert!(approx(x_beta.raw_similarity, 1.0));
}

/// T9 — incremental delete: an entity removed from `code_entities`
/// disappears from the cache after applying its id once.
#[test]
fn t9_incremental_delete() {
    let db = temp_db("t9");
    for i in 0..5 {
        let id = format!("d{i}");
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
            "m9",
            &unit(2, usize::try_from(i % 2).unwrap()),
            &format!("h{i}"),
        );
    }
    let stub = StubProvider::new("m9", 2).with_vector("q", vec![1.0, 0.0]);
    let client = refreshed_client(&db, stub, 32);
    assert_eq!(client.valid_count(), 5);

    // FK order: embedding rows reference code_entities, so the indexer
    // removes embeddings before the entity row.
    db.conn
        .execute("DELETE FROM entity_embeddings WHERE entity_id = 'd1'", [])
        .unwrap();
    db.conn
        .execute("DELETE FROM code_entities WHERE entity_id = 'd1'", [])
        .unwrap();
    let stats = client
        .apply_incremental(&db.conn, &["d1".to_string()])
        .unwrap();
    assert_eq!(stats.embedded, 0);
    assert_eq!(client.valid_count(), 4);

    let (results, _) = client.search("q", 10).unwrap();
    assert!(results.iter().all(|r| r.entity_id != "d1"));
    let rows: i64 = db
        .conn
        .query_row(
            "SELECT COUNT(*) FROM entity_embeddings WHERE entity_id = 'd1'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(rows, 0);
}

/// T10 — sentinel/compaction (behavioral): deleting >10% of entities
/// keeps `valid_count` exact and search correct over survivors.
#[test]
fn t10_delete_compaction_behavior() {
    let db = temp_db("t10");
    for i in 0..20 {
        let id = format!("e{i:02}");
        seed_entity(
            &db.conn,
            &id,
            &format!("func_{i}"),
            "Function",
            &format!("h{i}"),
            i,
        );
        seed_embedding(&db.conn, &id, "m10", &[1.0, 0.0], &format!("h{i}"));
    }
    let stub = StubProvider::new("m10", 2).with_vector("q", vec![1.0, 0.0]);
    let client = refreshed_client(&db, stub, 32);
    assert_eq!(client.valid_count(), 20);

    let deleted: Vec<String> = (0..5).map(|i| format!("e{i:02}")).collect();
    for id in &deleted {
        db.conn
            .execute(
                "DELETE FROM entity_embeddings WHERE entity_id = ?1",
                rusqlite::params![id],
            )
            .unwrap();
        db.conn
            .execute(
                "DELETE FROM code_entities WHERE entity_id = ?1",
                rusqlite::params![id],
            )
            .unwrap();
    }
    client.apply_incremental(&db.conn, &deleted).unwrap();
    assert_eq!(client.valid_count(), 15);

    let (results, _) = client.search("q", 20).unwrap();
    assert_eq!(results.len(), 15);
    assert!(results.iter().all(|r| !deleted.contains(&r.entity_id)));
}
