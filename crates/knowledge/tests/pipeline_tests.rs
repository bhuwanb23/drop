//! Sub-phase 1.12 pipeline tests (guides 5, 6, 7, 8, 9, 11):
//! progress accuracy, verification failure detection, duration
//! metadata, clear, concurrency, explicit-skips. Guides 1-4 and
//! 10/12 live in pipeline_tests_more.rs / pipeline_gate_tests.rs.
#![allow(clippy::unwrap_used, clippy::panic)]

use agent_core::config::KnowledgeConfig;
use agent_core::db;
use knowledge::coordinator::{run_index, IndexMode, IndexResult, PipelineProgress, StageStatus};
use knowledge::verification::{read_metadata, run_verification, CheckStatus, VerificationStatus};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

static SEQ: AtomicUsize = AtomicUsize::new(0);

fn project(tag: &str, files: &[(&str, &str)]) -> PathBuf {
    let n = SEQ.fetch_add(1, Ordering::SeqCst);
    let root = std::env::temp_dir().join(format!("agent-pipe-{tag}-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    for (rel, content) in files {
        let p = root.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, content).unwrap();
    }
    root
}

fn noop_progress() -> Arc<dyn Fn(PipelineProgress) + Send + Sync> {
    Arc::new(|_| {})
}

fn run_full(
    root: &Path,
    run_schema: bool,
    progress: Arc<dyn Fn(PipelineProgress) + Send + Sync>,
) -> IndexResult {
    let db_path = root.join(".agent/agent.db");
    run_index(
        root,
        db::open(&db_path).unwrap(),
        IndexMode::Full,
        1,
        &[],
        None,
        Some(1.0),
        run_schema,
        &KnowledgeConfig::default(),
        progress,
    )
    .unwrap()
}

fn open_db(root: &Path) -> rusqlite::Connection {
    db::open(&root.join(".agent/agent.db")).unwrap()
}

const FIXTURE: &[(&str, &str)] = &[
    (
        "src/lib.rs",
        "pub fn validate(x: i32) -> bool { x > 0 }\n\
         pub fn authenticate(x: i32) -> bool { validate(x) }\n",
    ),
    ("src/main.rs", "fn main() { let _ = authenticate(1); }\n"),
    ("app.py", "def helper():\n    return 1\n"),
];

/// Guide test 5 — progress reporting accuracy: all eleven stages
/// start in order, extraction progress is monotonic, and
/// PipelineCompleted is last.
#[test]
fn test5_progress_accuracy() {
    let root = project("progress", FIXTURE);
    let events: Arc<Mutex<Vec<PipelineProgress>>> = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&events);
    let progress: Arc<dyn Fn(PipelineProgress) + Send + Sync> =
        Arc::new(move |p| sink.lock().unwrap().push(p));
    let result = run_full(&root, true, progress);

    let events = events.lock().unwrap();
    let started: Vec<u8> = events
        .iter()
        .filter_map(|e| match e {
            PipelineProgress::StageStarted { stage_number, .. } => Some(*stage_number),
            _ => None,
        })
        .collect();
    assert_eq!(
        started,
        (1..=11).collect::<Vec<u8>>(),
        "all stages start in order"
    );
    assert!(matches!(
        events.last(),
        Some(PipelineProgress::PipelineCompleted { .. })
    ));
    let mut last_completed = 0u32;
    for e in events.iter() {
        if let PipelineProgress::StageProgress {
            stage_number: 4,
            items_completed,
            ..
        } = e
        {
            assert!(
                *items_completed >= last_completed,
                "stage-4 progress monotonic"
            );
            last_completed = *items_completed;
        }
    }
    let stage_numbers: Vec<u8> = result.stages.iter().map(|s| s.stage_number).collect();
    assert_eq!(stage_numbers, (1..=11).collect::<Vec<u8>>());
}

/// Guide test 11 — explicit skip: with no embedding service,
/// stage 7 is Skipped (not Failed) and the metadata records it.
#[test]
fn test11_no_embeddings_flag_skips() {
    let root = project("skip", FIXTURE);
    let result = run_full(&root, true, noop_progress());
    let stage7 = result
        .stages
        .iter()
        .find(|s| s.stage_number == 7)
        .expect("stage 7 recorded");
    assert_eq!(stage7.status, StageStatus::Skipped);
    assert_eq!(result.stages[1].status, StageStatus::Ok, "clear ran (Full)");

    let conn = open_db(&root);
    let meta = read_metadata(&conn).expect("metadata written");
    assert!(meta.stages.contains_key("7_embeddings"));
    assert_eq!(meta.stages.len(), 11);
}

/// Guide test 6 — verification catches a malformed entity:
/// empty name → V1 Fail → overall Fail.
#[test]
fn test6_verification_catches_malformed_entity() {
    let root = project("verify", FIXTURE);
    run_full(&root, true, noop_progress());
    let conn = open_db(&root);
    conn.execute(
        "INSERT INTO code_entities (entity_id, name, qualified_name, entity_type, \
         file_path, line_start, line_end, language, signature, community_id, is_test, \
         is_derived, indexed_at, git_commit) \
         VALUES ('bad1', '', 'm::broken', 'Function', 'src/x.rs', 1, 2, 'rust', \
         'fn broken()', 0, 0, 0, 0, 'c1')",
        [],
    )
    .unwrap();

    let report = run_verification(
        &conn,
        &root,
        &KnowledgeConfig::default(),
        "c1",
        true,
        &HashMap::new(),
        &HashMap::new(),
    );
    assert_eq!(report.overall_status, VerificationStatus::Fail);
    let v1 = report
        .checks
        .iter()
        .find(|c| c.check_id == "V1")
        .expect("V1 present");
    assert_eq!(v1.status, CheckStatus::Fail);
    assert!(v1.message.contains("empty name"), "message: {}", v1.message);
    assert_eq!(report.total_checks, 11);
}

/// Guide test 7 — rebuild duration recording: all eleven stage
/// durations and counts land in _schema_meta.index_metadata.
#[test]
fn test7_duration_recording() {
    let root = project("durations", FIXTURE);
    run_full(&root, true, noop_progress());
    let conn = open_db(&root);
    let meta = read_metadata(&conn).expect("metadata written");
    for key in [
        "1_git_state",
        "2_clear_index",
        "3_discover_files",
        "4_extract_entities",
        "5_resolve_edges",
        "6_bm25_index",
        "7_embeddings",
        "8_louvain_communities",
        "9_schema_graph",
        "10_verification",
        "11_finalize",
    ] {
        assert!(meta.stages.contains_key(key), "missing {key}");
    }
    assert!(meta.entity_count > 0);
    assert!(!meta.git_commit.is_empty());
    assert_eq!(meta.mode, "Full");
    assert!(!meta.verification_status.is_empty());
}

/// Guide test 8 — index clear: code tables emptied, schema graph
/// preserved, BM25 directory gone, metadata NULLed.
#[test]
fn test8_clear_preserves_schema_tables() {
    let root = project("clear", FIXTURE);
    let result = run_full(&root, true, noop_progress());
    assert!(result.entities_extracted > 0);
    let mut conn = open_db(&root);
    conn.execute(
        "INSERT INTO schema_tables (table_id, name, indexed_at, git_commit) \
         VALUES ('sentinel1', 'sentinel_table', 0, 'c1')",
        [],
    )
    .unwrap();
    let search_dir = root.join(knowledge::SEARCH_INDEX_REL_PATH);
    assert!(search_dir.exists(), "BM25 index built by the Full run");

    let report = knowledge::clear_index_data(&mut conn, &search_dir).unwrap();
    assert!(report.entities_removed > 0);
    assert!(report.search_dir_removed);
    assert!(!search_dir.exists());

    for table in [
        "code_entities",
        "entity_edges",
        "entity_embeddings",
        "communities",
        "dfpep_cache",
    ] {
        let n: i64 = conn
            .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 0, "{table} emptied by clear");
    }
    let sentinel: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM schema_tables WHERE table_id = 'sentinel1'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(sentinel, 1, "schema graph data preserved");
    assert!(read_metadata(&conn).is_none(), "metadata NULLed");
}

/// Guide test 9 — concurrent incremental reindex on two
/// connections (WAL): no deadlock or panic, and the final
/// entity count matches the single-run baseline.
#[test]
fn test9_concurrent_incremental_reindex() {
    let root = project("concurrent", FIXTURE);
    run_full(&root, true, noop_progress());
    let db_path = root.join(".agent/agent.db");
    let count_entities = |root: &Path| -> i64 {
        open_db(root)
            .query_row("SELECT COUNT(*) FROM code_entities", [], |r| r.get(0))
            .unwrap()
    };
    let baseline = count_entities(&root);
    assert!(baseline > 0);

    let mut handles = Vec::new();
    for _ in 0..2 {
        let root_c = root.clone();
        let db_c = db_path.clone();
        handles.push(std::thread::spawn(move || {
            let conn = db::open(&db_c).unwrap();
            run_index(
                &root_c,
                conn,
                IndexMode::Incremental,
                1,
                &[],
                None,
                Some(1.0),
                true,
                &KnowledgeConfig::default(),
                noop_progress(),
            )
        }));
    }
    for handle in handles {
        let res = handle.join().expect("reindex thread must not panic");
        assert!(res.is_ok(), "concurrent incremental reindex failed");
    }
    assert_eq!(count_entities(&root), baseline);
}
