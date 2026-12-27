//! Phase 0 audit checks for schema, FTS5, foreign keys, trace throughput,
//! concurrency, and the PEVG hand-calculation example.
#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use agent_core::db::{self, SCHEMA_VERSION};
use agent_core::trace::{compute_pevg, pevg_formula, PhaseTransitionReason, TraceEvent, Tracer};
use agent_core::types::{Phase, SessionId};
use rusqlite::params;
use uuid::Uuid;

fn temp_db(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "agent-audit-{tag}-{}-{}",
        std::process::id(),
        Uuid::new_v4()
    ));
    fs::create_dir_all(&dir).unwrap();
    dir.join("agent.db")
}

fn schema_audit() {
    let path = temp_db("schema");
    let conn = db::open(&path).unwrap();

    let journal: String = conn
        .query_row("PRAGMA journal_mode", [], |r| r.get(0))
        .unwrap();
    assert_eq!(journal.to_lowercase(), "wal");
    let page_size: i64 = conn
        .query_row("PRAGMA page_size", [], |r| r.get(0))
        .unwrap();
    assert_eq!(page_size, 8192);
    let synchronous: i64 = conn
        .query_row("PRAGMA synchronous", [], |r| r.get(0))
        .unwrap();
    assert_eq!(synchronous, 1);
    let foreign_keys: i64 = conn
        .query_row("PRAGMA foreign_keys", [], |r| r.get(0))
        .unwrap();
    assert_eq!(foreign_keys, 1);

    let version: i64 = conn
        .query_row(
            "SELECT schema_version FROM _schema_meta WHERE id = 1",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(version, SCHEMA_VERSION);

    let mut stmt = conn
        .prepare("SELECT name FROM sqlite_master WHERE type = 'table'")
        .unwrap();
    let tables: Vec<String> = stmt
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(|r| r.unwrap())
        .collect();
    for expected in [
        "_schema_meta",
        "sessions",
        "action_trace",
        "trace_payloads",
        "code_entities",
        "code_entities_fts",
        "entity_edges",
        "entity_embeddings",
        "read_cache",
        "schema_tables",
        "schema_columns",
        "schema_constraints",
        "schema_migrations",
        "test_baselines",
        "flaky_registry",
        "tig_snapshots",
        "tig_verdicts",
        "user_overrides",
        "constraints",
        "protected_work",
        "git_convention_cache",
        "process_registry",
        "package_audits",
        "project_memory",
        "project_memory_fts",
        "feasibility_checks",
        "task_plans",
        "compaction_gists",
    ] {
        assert!(tables.iter().any(|t| t == expected), "missing {expected}");
    }
    drop(stmt);

    let mut stmt = conn
        .prepare("SELECT name FROM sqlite_master WHERE type = 'index'")
        .unwrap();
    let indexes: Vec<String> = stmt
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(|r| r.unwrap())
        .collect();
    for expected in [
        "idx_code_entities_file",
        "idx_code_entities_name",
        "idx_code_entities_community",
        "idx_entity_edges_from",
        "idx_entity_edges_to",
    ] {
        assert!(indexes.iter().any(|i| i == expected), "missing {expected}");
    }
    drop(stmt);

    for (fts, expected_content) in [
        ("code_entities_fts", "code_entities"),
        ("project_memory_fts", "project_memory"),
    ] {
        let sql: String = conn
            .query_row(
                "SELECT sql FROM sqlite_master WHERE type = 'table' AND name = ?1",
                [fts],
                |r| r.get(0),
            )
            .unwrap();
        assert!(sql.contains(&format!("content='{expected_content}'")));
        assert!(sql.contains("content_rowid='rowid'"));
    }
    let trigger_count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'trigger'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(trigger_count, 6);

    conn.execute(
        "INSERT INTO code_entities (entity_id, name, qualified_name, entity_type,
            file_path, line_start, line_end, language, signature, body_hash,
            is_test, is_derived, is_public, indexed_at, git_commit)
         VALUES ('test-uuid', 'test_fn', 'crate::test_fn', 'Function',
            'src/lib.rs', 1, 10, 'rust', 'fn test_fn()', 'abc123',
            0, 0, 1, 1700000000, 'HEAD')",
        [],
    )
    .unwrap();
    let found: String = conn
        .query_row(
            "SELECT e.entity_id FROM code_entities_fts f
             JOIN code_entities e ON e.rowid = f.rowid
             WHERE code_entities_fts MATCH 'test_fn'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(found, "test-uuid");

    let blob = vec![0u8; 768 * 4];
    conn.execute(
        "INSERT INTO entity_embeddings (entity_id, embedding, model_name, created_at)
         VALUES ('test-uuid', ?1, 'nomic-embed-text', 1700000000)",
        params![blob],
    )
    .unwrap();
    let bytes: i64 = conn
        .query_row(
            "SELECT LENGTH(embedding) FROM entity_embeddings WHERE entity_id = 'test-uuid'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(bytes, 3072);

    let edge_err = conn
        .execute(
            "INSERT INTO entity_edges (edge_id, from_entity_id, to_entity_id, from_qualified_name, to_qualified_name, edge_type, weight, git_commit)
             VALUES ('edge-uuid', 'test-uuid', 'nonexistent-uuid', 'test.entity', 'missing.entity', 'Calls', 1.0, 'HEAD')",
            [],
        )
        .unwrap_err();
    assert!(edge_err
        .to_string()
        .contains("FOREIGN KEY constraint failed"));

    let trace_err = conn
        .execute(
            "INSERT INTO action_trace (trace_id, session_id, turn_number, phase, action_type, created_at)
             VALUES ('trace-bad', 'missing-session', 1, 'ORIENT', 'TOOL_CALL', 0)",
            [],
        )
        .unwrap_err();
    assert!(trace_err
        .to_string()
        .contains("FOREIGN KEY constraint failed"));

    // Update every FTS-indexed column (name, qualified_name, signature);
    // updating only `name` would leave 'test_fn' tokenized in the others.
    conn.execute(
        "UPDATE code_entities SET name = 'other_thing',
            qualified_name = 'crate::other_thing',
            signature = 'fn other_thing()'
         WHERE entity_id = 'test-uuid'",
        [],
    )
    .unwrap();
    let updated: String = conn
        .query_row(
            "SELECT e.entity_id FROM code_entities_fts f
             JOIN code_entities e ON e.rowid = f.rowid
             WHERE code_entities_fts MATCH 'other_thing'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(updated, "test-uuid");
    let old_count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM code_entities_fts WHERE code_entities_fts MATCH 'test_fn'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(old_count, 0);

    conn.execute(
        "DELETE FROM entity_embeddings WHERE entity_id = 'test-uuid'",
        [],
    )
    .unwrap();
    conn.execute(
        "DELETE FROM code_entities WHERE entity_id = 'test-uuid'",
        [],
    )
    .unwrap();
    let remaining: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM code_entities_fts WHERE code_entities_fts MATCH 'test_fn'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(remaining, 0);

    drop(conn);
    fs::remove_dir_all(path.parent().unwrap()).ok();
}

#[test]
fn schema_pragmas_fts_blobs_and_foreign_keys() {
    schema_audit();
}

#[test]
fn insert_1000_trace_rows_in_one_transaction_is_fast() {
    let conn = db::open_in_memory().unwrap();
    conn.execute(
        "INSERT INTO sessions (session_id, task_description, status, phase, project_root, created_at, updated_at)
         VALUES ('perf-session', 'perf', 'RUNNING', 'ORIENT', '.', 0, 0)",
        [],
    )
    .unwrap();
    let started = Instant::now();
    {
        let tx = conn.unchecked_transaction().unwrap();
        for i in 0..1000 {
            tx.execute(
                "INSERT INTO action_trace (trace_id, session_id, turn_number, sequence_number,
                    phase, action_type, created_at)
                 VALUES (?1, 'perf-session', 1, ?2, 'EXECUTE', 'TOOL_CALL', 0)",
                params![Uuid::new_v4().to_string(), i],
            )
            .unwrap();
        }
        tx.commit().unwrap();
    }
    let elapsed = started.elapsed();
    let count: i64 = conn
        .query_row("SELECT COUNT(*) FROM action_trace", [], |r| r.get(0))
        .unwrap();
    assert_eq!(count, 1000);
    assert!(
        elapsed < Duration::from_millis(100),
        "1000 rows took {elapsed:?}"
    );
}

fn phase_event() -> TraceEvent {
    TraceEvent::PhaseTransition {
        from_phase: Phase::Orient,
        to_phase: Phase::Plan,
        turns_in_from_phase: 1,
        tokens_in_from_phase: 100,
        reason: PhaseTransitionReason::NaturalCompletion,
        output_summary: "done".into(),
    }
}

#[test]
fn tracer_concurrent_writes_and_throughput() {
    let tracer = Arc::new(Tracer::in_memory(SessionId::new(), None, None).unwrap());
    let mut handles = Vec::new();
    for _ in 0..10 {
        let tracer = Arc::clone(&tracer);
        handles.push(std::thread::spawn(move || tracer.record(phase_event())));
    }
    for handle in handles {
        handle.join().unwrap().unwrap();
    }
    let rows: Vec<i64> = tracer.with_connection(|conn| {
        let mut stmt = conn
            .prepare("SELECT sequence_number FROM action_trace ORDER BY sequence_number")
            .unwrap();
        stmt.query_map([], |r| r.get(0))
            .unwrap()
            .map(|r| r.unwrap())
            .collect()
    });
    assert_eq!(rows.len(), 10);
    assert_eq!(rows, (1..=10).collect::<Vec<i64>>());

    let started = Instant::now();
    for _ in 0..100 {
        tracer.record(phase_event()).unwrap();
    }
    let elapsed = started.elapsed();
    let total: i64 = tracer.with_connection(|conn| {
        conn.query_row("SELECT COUNT(*) FROM action_trace", [], |r| r.get(0))
            .unwrap()
    });
    assert_eq!(total, 110);
    assert!(
        elapsed < Duration::from_millis(600),
        "100 trace writes took {elapsed:?}"
    );
}

#[test]
fn pevg_matches_audit_example_c03_t2() {
    let session_id = SessionId::new();
    let conn = db::open_in_memory().unwrap();
    conn.execute(
        "INSERT INTO sessions (session_id, task_description, status, phase, project_root, created_at, updated_at)
         VALUES (?1, 'pevg', 'RUNNING', 'ORIENT', '.', 0, 0)",
        params![session_id.to_string()],
    )
    .unwrap();
    for turn in 1..=10u32 {
        let (fwd, back) = match turn {
            1 => (2, 0),
            2 => (0, 2),
            3 => (1, 0),
            4 => (2, 2),
            8 => (1, 0),
            _ => (0, 0),
        };
        conn.execute(
            "INSERT INTO action_trace (trace_id, session_id, turn_number, sequence_number,
                phase, action_type, forward_signals, backward_signals, tokens_this_turn, created_at)
             VALUES (?1, ?2, ?3, ?4, 'EXECUTE', 'MODEL_RESPONSE', ?5, ?6, 300, 0)",
            params![
                Uuid::new_v4().to_string(),
                session_id.to_string(),
                turn,
                turn,
                fwd,
                back
            ],
        )
        .unwrap();
    }
    let result = compute_pevg(&conn, session_id, 10_000, 10).unwrap();
    // F=6, B=4, C=3000/10000=0.3, T=2 trailing turns (9 and 10).
    let expected = pevg_formula(6, 4, 3_000, 10_000, 2);
    assert!((result.score - expected).abs() < 1e-6);
    assert_eq!(result.forward_signals, 6);
    assert_eq!(result.backward_signals, 4);
    assert_eq!(result.trailing_no_forward_turns, 2);
    assert_eq!(result.tokens_used, 3_000);
}
