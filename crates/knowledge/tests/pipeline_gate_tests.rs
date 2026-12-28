//! Sub-phase 1.12 own-workspace gate (guide tests 10/12 merged):
//! full pipeline over this repository into a temp DB — no Fail
//! verification checks, >1000 entities, BM25 finds Tracer,
//! read tools work, < 120s. Semantic assertions degrade to
//! structural ones when Ollama is unavailable (see 1.12 doc).
#![allow(clippy::unwrap_used, clippy::panic)]

use agent_core::config::KnowledgeConfig;
use agent_core::db;
use knowledge::coordinator::{run_index, IndexMode, PipelineProgress};
use knowledge::read_tools::{get_callers_tool, get_entity, GetCallersOutcome, GetEntityOutcome};
use knowledge::search::{SearchOptions, SearchService};
use knowledge::verification::CheckStatus;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

#[test]
fn test10_own_workspace_gate() {
    let workspace_raw = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let workspace = workspace_raw.canonicalize().unwrap();
    let tag = format!(
        "agent-pipe-gate-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    );
    let db_dir = std::env::temp_dir().join(tag);
    std::fs::create_dir_all(&db_dir).unwrap();
    let db_path = db_dir.join("gate.db");
    // Isolate the workspace BM25 index: run_index writes root-relative
    // (into the real .agent/search_index). Park any existing index
    // aside and restore it at the end so full-suite runs cannot
    // pollute the developer's index with temp-DB documents.
    let search_dir = workspace.join(knowledge::SEARCH_INDEX_REL_PATH);
    // Same-volume parking spot (rename cannot cross volumes).
    let parked = workspace
        .join(".agent")
        .join(format!("search_index.parked-{}", std::process::id()));
    let had_index = search_dir.exists();
    if had_index {
        std::fs::rename(&search_dir, &parked).unwrap();
    }
    let conn = db::open(&db_path).unwrap();

    let progress: Arc<dyn Fn(PipelineProgress) + Send + Sync> = Arc::new(|_| {});
    let start = Instant::now();
    let result = run_index(
        &workspace,
        conn,
        IndexMode::Full,
        0,
        &[],
        None,
        Some(1.0),
        true,
        &KnowledgeConfig::default(),
        progress,
    )
    .unwrap();
    let elapsed = start.elapsed();
    assert!(
        elapsed < Duration::from_secs(120),
        "own-workspace run took {elapsed:?} (>= 120s)"
    );
    assert!(
        result.entities_extracted > 1000,
        "expected >1000 entities, got {}",
        result.entities_extracted
    );

    let report = result.verification.expect("verification ran");
    let fails: Vec<&str> = report
        .checks
        .iter()
        .filter(|c| c.status == CheckStatus::Fail)
        .map(|c| c.check_id.as_str())
        .collect();
    assert!(
        fails.is_empty(),
        "no Fail checks on own workspace, got {fails:?}"
    );

    let conn = db::open(&db_path).unwrap();
    let dir = workspace.join(knowledge::SEARCH_INDEX_REL_PATH);
    let (svc, _) = SearchService::open_or_create(&dir, &conn).unwrap();
    let hits = svc
        .search(
            &conn,
            "Tracer",
            &SearchOptions {
                limit: 10,
                internal_limit: None,
                entity_type_filter: None,
                language_filter: None,
                exclude_tests: false,
                community_bias: None,
            },
        )
        .unwrap();
    assert!(!hits.is_empty(), "BM25 finds Tracer in own workspace");

    let entity = get_entity(&conn, &workspace, "Tracer", None, false, None).unwrap();
    assert!(
        matches!(entity, GetEntityOutcome::One(_) | GetEntityOutcome::Many(_)),
        "get_entity resolves Tracer"
    );
    let callers = get_callers_tool(&conn, "record", None, 1).unwrap();
    assert!(
        !matches!(callers, GetCallersOutcome::NotFound),
        "get_callers resolves record"
    );

    // Restore the developer's parked BM25 index (see isolation note
    // at the top); drop the service first so Windows file locks clear.
    drop(svc);
    drop(conn);
    let _ = std::fs::remove_dir_all(&search_dir);
    if had_index {
        std::fs::rename(&parked, &search_dir).unwrap();
    }
}
