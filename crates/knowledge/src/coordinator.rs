//! Indexer coordinator (sub-phase 1.2): orchestrates walker → detector →
//! parallel extraction → single-threaded batch writer, with a progress
//! callback. Entry point for `agent index rebuild` (Full) and
//! session-start/file-watcher reindexing (Incremental).
//!
//! Pipeline: a producer thread walks + detects and pushes work items into
//! a bounded channel (256 — backpressure keeps memory flat); worker
//! threads (thread-local `ParserRegistry`, `catch_unwind` per file) parse
//! and push results into a second bounded channel; the calling thread
//! collects and owns the only DB writer.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::sync_channel;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use agent_core::types::{AgentError, Language};
use chrono::Utc;

use crate::detector::{self, CachedIndex, Change};
use crate::extract::ParseContext;
use crate::parser::ParserRegistry;
use crate::walker::{self, WalkStats};
use crate::writer::{BatchWriter, FileWrite, EDGE_BATCH, ENTITY_BATCH};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IndexMode {
    /// Ignore the detector; clear and rebuild everything.
    Full,
    /// Only extract files whose content hash or commit changed.
    Incremental,
}

#[derive(Debug, Clone, PartialEq)]
pub struct IndexResult {
    /// Every file outcome the walker produced (indexed + all skip classes).
    pub files_scanned: u32,
    pub files_skipped_unchanged: u32,
    pub files_indexed: u32,
    pub files_skipped_unsupported: u32,
    pub files_skipped_error: u32,
    pub entities_extracted: u32,
    pub edges_extracted: u32,
    pub duration_ms: u64,
    pub git_commit: String,
    pub entities_per_language: HashMap<Language, u32>,
    /// Stub-resolution outcome for this run (sub-phase 1.3). Incremental
    /// no-ops (nothing queued) report zeroed stats.
    pub resolution: Option<crate::resolve::ResolutionStats>,
    /// BM25/Tantivy index outcome for this run (sub-phase 1.4); `None`
    /// when the search index could not be maintained (logged, never
    /// fatal — SQLite remains the source of truth).
    pub bm25: Option<crate::search::Bm25Stats>,
    /// Semantic embedding outcome for this run (sub-phase 1.5); `None`
    /// when embeddings were skipped or the pass failed (logged — the
    /// index simply degrades to BM25-only retrieval).
    pub embeddings: Option<crate::embed::EmbeddingStats>,
    /// Louvain community-detection outcome for this run (sub-phase
    /// 1.7); `None` when detection was not requested or failed
    /// (logged — search simply runs without community coherence).
    pub communities: Option<crate::louvain::CommunityStats>,
    /// SAMI schema-graph outcome for this run (sub-phase 1.10);
    /// `None` when the build failed (logged — never fatal).
    pub schema: Option<crate::sami::SchemaStats>,
    /// Per-stage outcomes for the eleven-stage pipeline (1.12).
    pub stages: Vec<StageResult>,
    /// Stage-10 verification report for this run (1.12).
    pub verification: Option<crate::verification::VerificationReport>,
}

/// Pipeline progress events (sub-phase 1.12): replaces the plain
/// `{current, total}` counter so stages can be reported, timed,
/// and warned about individually.
#[derive(Debug, Clone, PartialEq)]
pub enum PipelineProgress {
    StageStarted {
        stage_number: u8,
        stage_name: String,
        estimated_items: Option<u32>,
    },
    StageProgress {
        stage_number: u8,
        items_completed: u32,
        items_total: u32,
    },
    StageCompleted {
        stage_number: u8,
        stage_name: String,
        duration_ms: u64,
        items_processed: u32,
        warnings: Vec<String>,
        errors: Vec<String>,
    },
    StageFailed {
        stage_number: u8,
        error: String,
        is_fatal: bool,
    },
    PipelineCompleted {
        total_duration_ms: u64,
        entities: u32,
        edges: u32,
        communities: u32,
        embeddings: u32,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StageStatus {
    Ok,
    Warn,
    Skipped,
    Failed,
}

impl StageStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            StageStatus::Ok => "Ok",
            StageStatus::Warn => "Warn",
            StageStatus::Skipped => "Skipped",
            StageStatus::Failed => "Failed",
        }
    }
}

/// One pipeline stage's recorded outcome (sub-phase 1.12).
#[derive(Debug, Clone, PartialEq)]
pub struct StageResult {
    pub stage_number: u8,
    pub stage_name: String,
    pub duration_ms: u64,
    pub status: StageStatus,
    pub items_processed: u32,
    pub warnings: Vec<String>,
}

/// Record a completed stage: push its `StageResult` and emit the
/// matching `StageCompleted` event.
#[allow(clippy::too_many_arguments)]
fn finish_stage(
    progress: &Arc<dyn Fn(PipelineProgress) + Send + Sync>,
    stages: &mut Vec<StageResult>,
    stage_number: u8,
    stage_name: &str,
    started: Instant,
    status: StageStatus,
    items_processed: u32,
    warnings: Vec<String>,
    errors: Vec<String>,
) {
    let duration_ms = started.elapsed().as_millis() as u64;
    stages.push(StageResult {
        stage_number,
        stage_name: stage_name.to_string(),
        duration_ms,
        status,
        items_processed,
        warnings: warnings.clone(),
    });
    progress(PipelineProgress::StageCompleted {
        stage_number,
        stage_name: stage_name.to_string(),
        duration_ms,
        items_processed,
        warnings,
        errors,
    });
}

/// Record a failed stage (fatal or warn-and-continue per the
/// stage failure policy) and emit `StageFailed`.
fn fail_stage(
    progress: &Arc<dyn Fn(PipelineProgress) + Send + Sync>,
    stages: &mut Vec<StageResult>,
    stage_number: u8,
    stage_name: &str,
    started: Instant,
    status: StageStatus,
    error: String,
) {
    let duration_ms = started.elapsed().as_millis() as u64;
    stages.push(StageResult {
        stage_number,
        stage_name: stage_name.to_string(),
        duration_ms,
        status,
        items_processed: 0,
        warnings: vec![error.clone()],
    });
    progress(PipelineProgress::StageFailed {
        stage_number,
        error,
        is_fatal: status == StageStatus::Failed,
    });
}

fn stage_slug(stage_name: &str) -> String {
    stage_name.to_lowercase().replace(' ', "_")
}

struct WorkItem {
    rel_path: PathBuf,
    language: Language,
    bytes: Vec<u8>,
    file_hash: String,
}

enum WorkerMsg {
    Done(FileWrite),
    Failed,
}

struct ProducerReport {
    walk_stats: WalkStats,
    items_len: u32,
    skipped_unchanged: u32,
    skipped_error: u32,
    /// Relative paths actually queued for extraction (incremental
    /// resolution scope in sub-phase 1.3).
    queued_files: Vec<String>,
}

thread_local! {
    static REGISTRY: ParserRegistry = ParserRegistry::new();
}

fn internal(message: String) -> AgentError {
    AgentError::Internal {
        message,
        context: Some("knowledge::coordinator".to_string()),
    }
}

fn process_item(item: WorkItem, ctx: &ParseContext) -> WorkerMsg {
    let rel_path = item.rel_path.clone();
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        REGISTRY
            .with(|registry| registry.parse_file(&item.rel_path, item.language, &item.bytes, ctx))
    }));
    match outcome {
        Ok(outcome) => WorkerMsg::Done(FileWrite {
            rel_path,
            language: item.language,
            file_hash: item.file_hash,
            git_commit: ctx.git_commit.clone(),
            indexed_at: ctx.indexed_at.timestamp(),
            outcome,
        }),
        Err(_) => {
            log::debug!("indexer: worker panicked on {}", item.rel_path.display());
            WorkerMsg::Failed
        }
    }
}

/// Run one indexing pass, taking ownership of `conn` for the writer.
/// `workers == 0` means `available_parallelism` (min 1).
/// `progress` is invoked from the calling thread every 100 files or 500ms.
#[allow(clippy::too_many_arguments)]
pub fn run_index(
    root: &Path,
    conn: rusqlite::Connection,
    mode: IndexMode,
    workers: usize,
    languages: &[Language],
    embedding: Option<&crate::embed::EmbeddingService>,
    louvain_resolution: Option<f32>,
    run_schema: bool,
    knowledge_config: &agent_core::config::KnowledgeConfig,
    progress: Arc<dyn Fn(PipelineProgress) + Send + Sync>,
) -> Result<IndexResult, AgentError> {
    let started = Instant::now();
    let mut stages: Vec<StageResult> = Vec::new();
    // Stage 1 — git state capture (fatal by policy; head_commit is
    // infallible by construction, returning "unknown" off-repo).
    progress(PipelineProgress::StageStarted {
        stage_number: 1,
        stage_name: "Git state".to_string(),
        estimated_items: None,
    });
    let stage_start = Instant::now();
    let git_commit = detector::head_commit(root);
    finish_stage(
        &progress,
        &mut stages,
        1,
        "Git state",
        stage_start,
        StageStatus::Ok,
        0,
        Vec::new(),
        Vec::new(),
    );
    let indexed_at = Utc::now();
    let ctx = ParseContext {
        git_commit: git_commit.clone(),
        indexed_at,
    };
    let mut writer = BatchWriter::new(conn);
    // Previous rebuild record (Stage-11 output of the last run):
    // feeds the V11 regression check at Stage 10.
    let prev_meta = crate::verification::read_metadata(writer.connection_mut());
    let prev_stage_ms: HashMap<u8, u64> = prev_meta
        .as_ref()
        .map_or_else(HashMap::new, crate::verification::prev_stage_durations);
    // Stage 2 — clear (Full only; fatal on failure).
    progress(PipelineProgress::StageStarted {
        stage_number: 2,
        stage_name: "Clear index".to_string(),
        estimated_items: None,
    });
    let stage_start = Instant::now();
    if mode == IndexMode::Full {
        match writer.clear_all() {
            Ok(()) => finish_stage(
                &progress,
                &mut stages,
                2,
                "Clear index",
                stage_start,
                StageStatus::Ok,
                0,
                Vec::new(),
                Vec::new(),
            ),
            Err(e) => {
                let msg = format!("clear index: {e}");
                fail_stage(
                    &progress,
                    &mut stages,
                    2,
                    "Clear index",
                    stage_start,
                    StageStatus::Failed,
                    msg.clone(),
                );
                return Err(internal(msg));
            }
        }
    } else {
        finish_stage(
            &progress,
            &mut stages,
            2,
            "Clear index",
            stage_start,
            StageStatus::Skipped,
            0,
            vec!["incremental mode — clear skipped".to_string()],
            Vec::new(),
        );
    }
    let cache: Arc<HashMap<String, CachedIndex>> = Arc::new(if mode == IndexMode::Incremental {
        writer
            .load_all_cache()
            .map_err(|e| internal(format!("load file cache: {e}")))?
    } else {
        HashMap::new()
    });

    let (work_tx, work_rx) = sync_channel::<WorkItem>(256);
    let (result_tx, result_rx) = sync_channel::<WorkerMsg>(256);
    let work_rx = Arc::new(Mutex::new(work_rx));

    let total_hint = Arc::new(AtomicU32::new(0));
    let producer_root = root.to_path_buf();
    let producer_commit = git_commit.clone();
    let language_filter: Vec<Language> = languages.to_vec();
    let producer_total = Arc::clone(&total_hint);
    // Stage 3 — file discovery (producer thread); completion is
    // reported after the producer joins, below.
    progress(PipelineProgress::StageStarted {
        stage_number: 3,
        stage_name: "Discover files".to_string(),
        estimated_items: None,
    });
    let discovery_start = Instant::now();
    let producer = std::thread::spawn(move || {
        let (items, walk_stats) = walker::walk(&producer_root);
        let items_len = items.len() as u32;
        producer_total.store(items_len, Ordering::Relaxed);
        let mut skipped_unchanged = 0u32;
        let mut skipped_error = 0u32;
        let mut queued_files: Vec<String> = Vec::new();
        for item in &items {
            if !language_filter.is_empty() && !language_filter.contains(&item.language) {
                continue;
            }
            let rel_str = item.rel_path.to_string_lossy().replace('\\', "/");
            let bytes = match std::fs::read(producer_root.join(&item.rel_path)) {
                Ok(b) => b,
                Err(e) => {
                    log::debug!("indexer: cannot read {}: {e}", item.rel_path.display());
                    skipped_error += 1;
                    continue;
                }
            };
            let hash = detector::file_hash(&bytes);
            if mode == IndexMode::Incremental {
                let stored = cache.get(&rel_str);
                if detector::classify(stored, &hash, &producer_commit) == Change::Unchanged {
                    skipped_unchanged += 1;
                    continue;
                }
            }
            queued_files.push(rel_str.clone());
            let item = WorkItem {
                rel_path: item.rel_path.clone(),
                language: item.language,
                bytes,
                file_hash: hash,
            };
            if work_tx.send(item).is_err() {
                break;
            }
        }
        ProducerReport {
            walk_stats,
            items_len,
            skipped_unchanged,
            skipped_error,
            queued_files,
        }
    });

    let worker_count = if workers == 0 {
        std::thread::available_parallelism().map_or(4, |n| n.get())
    } else {
        workers
    }
    .max(1);
    let mut worker_handles = Vec::new();
    for _ in 0..worker_count {
        let rx = Arc::clone(&work_rx);
        let tx = result_tx.clone();
        let ctx = ctx.clone();
        worker_handles.push(std::thread::spawn(move || loop {
            let next = {
                let guard = rx.lock().unwrap_or_else(|p| p.into_inner());
                guard.recv()
            };
            let Ok(item) = next else { break };
            if tx.send(process_item(item, &ctx)).is_err() {
                break;
            }
        }));
    }
    drop(result_tx);

    // Stage 4 — entity extraction (collector loop below).
    progress(PipelineProgress::StageStarted {
        stage_number: 4,
        stage_name: "Extract entities".to_string(),
        estimated_items: Some(total_hint.load(Ordering::Relaxed)),
    });
    let extraction_start = Instant::now();

    // Collector on this thread: sole writer, owns batching + progress.
    let mut batch: Vec<FileWrite> = Vec::new();
    let mut batch_entities = 0usize;
    let mut batch_edges = 0usize;
    let mut entities_total = 0u32;
    let mut edges_total = 0u32;
    let mut files_indexed = 0u32;
    let mut worker_failed = 0u32;
    let mut per_language: HashMap<Language, u32> = HashMap::new();
    let mut done = 0u32;
    let mut last_emit = Instant::now();
    let mut flush = |writer: &mut BatchWriter,
                     batch: &mut Vec<FileWrite>,
                     batch_entities: &mut usize,
                     batch_edges: &mut usize|
     -> Result<(), rusqlite::Error> {
        if batch.is_empty() {
            return Ok(());
        }
        let counts = writer.flush(batch)?;
        for (file, (entities, edges)) in batch.iter().zip(&counts) {
            entities_total += entities;
            edges_total += edges;
            *per_language.entry(file.language).or_default() += entities;
        }
        batch.clear();
        *batch_entities = 0;
        *batch_edges = 0;
        Ok(())
    };

    for msg in result_rx {
        match msg {
            WorkerMsg::Done(file) => {
                batch_entities += file.outcome.entities.len();
                batch_edges += file.outcome.edges.len();
                batch.push(file);
                files_indexed += 1;
            }
            WorkerMsg::Failed => worker_failed += 1,
        }
        done += 1;
        if batch_entities >= ENTITY_BATCH || batch_edges >= EDGE_BATCH {
            flush(
                &mut writer,
                &mut batch,
                &mut batch_entities,
                &mut batch_edges,
            )
            .map_err(|e| internal(format!("write batch: {e}")))?;
        }
        if done.is_multiple_of(100) || last_emit.elapsed().as_millis() >= 500 {
            progress(PipelineProgress::StageProgress {
                stage_number: 4,
                items_completed: done,
                items_total: total_hint.load(Ordering::Relaxed),
            });
            last_emit = Instant::now();
        }
    }
    flush(
        &mut writer,
        &mut batch,
        &mut batch_entities,
        &mut batch_edges,
    )
    .map_err(|e| internal(format!("write batch: {e}")))?;
    progress(PipelineProgress::StageProgress {
        stage_number: 4,
        items_completed: done,
        items_total: total_hint.load(Ordering::Relaxed),
    });

    for handle in worker_handles {
        let _ = handle.join();
    }
    let report = producer
        .join()
        .map_err(|_| internal("producer thread panicked".to_string()))?;

    finish_stage(
        &progress,
        &mut stages,
        3,
        "Discover files",
        discovery_start,
        if report.skipped_error > 0 {
            StageStatus::Warn
        } else {
            StageStatus::Ok
        },
        report.items_len,
        if report.skipped_error > 0 {
            vec![format!("{} files could not be read", report.skipped_error)]
        } else {
            Vec::new()
        },
        Vec::new(),
    );
    finish_stage(
        &progress,
        &mut stages,
        4,
        "Extract entities",
        extraction_start,
        if worker_failed > 0 {
            StageStatus::Warn
        } else {
            StageStatus::Ok
        },
        files_indexed,
        if worker_failed > 0 {
            vec![format!("{worker_failed} files failed extraction")]
        } else {
            Vec::new()
        },
        Vec::new(),
    );

    // Stage 5 — edge resolution (sub-phase 1.3): turn this run's
    // stubs into entity_edges. Full re-resolves everything;
    // Incremental resolves only queued files' stubs plus the
    // retarget sweep. Partial on failure: unresolved stubs are
    // logged and the run continues without those edges.
    progress(PipelineProgress::StageStarted {
        stage_number: 5,
        stage_name: "Resolve edges".to_string(),
        estimated_items: None,
    });
    let stage_start = Instant::now();
    let resolution_result = match mode {
        IndexMode::Full => crate::resolve::resolve_all(writer.connection_mut(), root),
        IndexMode::Incremental => {
            if report.queued_files.is_empty() {
                Ok(crate::resolve::ResolutionStats::default())
            } else {
                crate::resolve::resolve_files(writer.connection_mut(), root, &report.queued_files)
            }
        }
    };
    let resolution = match resolution_result {
        Ok(stats) => {
            let items = stats.stubs_processed;
            finish_stage(
                &progress,
                &mut stages,
                5,
                "Resolve edges",
                stage_start,
                StageStatus::Ok,
                items,
                Vec::new(),
                Vec::new(),
            );
            Some(stats)
        }
        Err(e) => {
            fail_stage(
                &progress,
                &mut stages,
                5,
                "Resolve edges",
                stage_start,
                StageStatus::Warn,
                format!("resolve edges: {e}"),
            );
            None
        }
    };

    // Stage 6 — BM25 index (sub-phase 1.4; skip-on-fail, SQLite
    // remains the source of truth).
    progress(PipelineProgress::StageStarted {
        stage_number: 6,
        stage_name: "BM25 index".to_string(),
        estimated_items: None,
    });
    let stage_start = Instant::now();
    let bm25 = bm25_step(root, writer.connection_mut(), mode, &report.queued_files);
    match &bm25 {
        Some(stats) => finish_stage(
            &progress,
            &mut stages,
            6,
            "BM25 index",
            stage_start,
            StageStatus::Ok,
            u32::try_from(stats.documents).unwrap_or(u32::MAX),
            Vec::new(),
            Vec::new(),
        ),
        None => fail_stage(
            &progress,
            &mut stages,
            6,
            "BM25 index",
            stage_start,
            StageStatus::Warn,
            "BM25 index unavailable (see logs)".to_string(),
        ),
    }

    // Stage 7 — semantic embeddings (sub-phase 1.5; synchronous
    // pass, failures degrade to BM25-only, never fatal).
    progress(PipelineProgress::StageStarted {
        stage_number: 7,
        stage_name: "Embeddings".to_string(),
        estimated_items: None,
    });
    let stage_start = Instant::now();
    let embeddings_skipped = embedding.is_none();
    let embeddings = embedding.and_then(|service| embedding_step(writer.connection_mut(), service));
    if embeddings_skipped {
        finish_stage(
            &progress,
            &mut stages,
            7,
            "Embeddings",
            stage_start,
            StageStatus::Skipped,
            0,
            vec!["no embedding service (skipped)".to_string()],
            Vec::new(),
        );
    } else {
        match &embeddings {
            Some(stats) => finish_stage(
                &progress,
                &mut stages,
                7,
                "Embeddings",
                stage_start,
                StageStatus::Ok,
                stats.embedded,
                Vec::new(),
                Vec::new(),
            ),
            None => fail_stage(
                &progress,
                &mut stages,
                7,
                "Embeddings",
                stage_start,
                StageStatus::Warn,
                "embedding pass failed (see logs)".to_string(),
            ),
        }
    }

    // Stage 8 — Louvain community detection (sub-phase 1.7, full
    // re-run on both modes; failures degrade gracefully).
    progress(PipelineProgress::StageStarted {
        stage_number: 8,
        stage_name: "Louvain communities".to_string(),
        estimated_items: None,
    });
    let stage_start = Instant::now();
    let communities = louvain_resolution
        .and_then(|resolution| louvain_step(writer.connection_mut(), root, resolution));
    match louvain_resolution {
        None => finish_stage(
            &progress,
            &mut stages,
            8,
            "Louvain communities",
            stage_start,
            StageStatus::Skipped,
            0,
            vec!["not requested".to_string()],
            Vec::new(),
        ),
        Some(_) => match &communities {
            Some(stats) => finish_stage(
                &progress,
                &mut stages,
                8,
                "Louvain communities",
                stage_start,
                StageStatus::Ok,
                stats.communities,
                Vec::new(),
                Vec::new(),
            ),
            None => fail_stage(
                &progress,
                &mut stages,
                8,
                "Louvain communities",
                stage_start,
                StageStatus::Warn,
                "community detection failed (see logs)".to_string(),
            ),
        },
    }

    // Stage 9 — SAMI schema graph (sub-phase 1.10; warn-never-fail,
    // or skipped entirely by --no-schema).
    progress(PipelineProgress::StageStarted {
        stage_number: 9,
        stage_name: "Schema graph".to_string(),
        estimated_items: None,
    });
    let stage_start = Instant::now();
    let schema = run_schema.then(|| sami_step(writer.connection_mut(), root, &git_commit));
    let schema = schema.flatten();
    if !run_schema {
        finish_stage(
            &progress,
            &mut stages,
            9,
            "Schema graph",
            stage_start,
            StageStatus::Skipped,
            0,
            vec!["disabled by --no-schema".to_string()],
            Vec::new(),
        );
    } else {
        match &schema {
            Some(stats) => finish_stage(
                &progress,
                &mut stages,
                9,
                "Schema graph",
                stage_start,
                StageStatus::Ok,
                u32::try_from(stats.tables).unwrap_or(u32::MAX),
                Vec::new(),
                Vec::new(),
            ),
            None => fail_stage(
                &progress,
                &mut stages,
                9,
                "Schema graph",
                stage_start,
                StageStatus::Warn,
                "schema graph build failed (see logs)".to_string(),
            ),
        }
    }

    // Stage 10 — verification pass (sub-phase 1.12; always runs,
    // never aborts the pipeline).
    progress(PipelineProgress::StageStarted {
        stage_number: 10,
        stage_name: "Verification".to_string(),
        estimated_items: None,
    });
    let stage_start = Instant::now();
    let current_stage_ms: HashMap<u8, u64> = stages
        .iter()
        .map(|s| (s.stage_number, s.duration_ms))
        .collect();
    let vreport = crate::verification::run_verification(
        writer.connection_mut(),
        root,
        knowledge_config,
        &git_commit,
        embeddings_skipped,
        &prev_stage_ms,
        &current_stage_ms,
    );
    let (v_status, v_warnings, v_errors) = match vreport.overall_status {
        crate::verification::VerificationStatus::Pass => (StageStatus::Ok, Vec::new(), Vec::new()),
        crate::verification::VerificationStatus::PassWithWarnings => (
            StageStatus::Warn,
            vreport
                .checks
                .iter()
                .filter(|c| c.status == crate::verification::CheckStatus::Warn)
                .map(|c| format!("{}: {}", c.check_id, c.message))
                .collect(),
            Vec::new(),
        ),
        crate::verification::VerificationStatus::Fail => (
            StageStatus::Failed,
            Vec::new(),
            vreport
                .checks
                .iter()
                .filter(|c| c.status == crate::verification::CheckStatus::Fail)
                .map(|c| format!("{}: {}", c.check_id, c.message))
                .collect(),
        ),
    };
    finish_stage(
        &progress,
        &mut stages,
        10,
        "Verification",
        stage_start,
        v_status,
        vreport.passed,
        v_warnings,
        v_errors,
    );

    // Stage 11 — finalize: persist the rebuild metadata record.
    // The stage result is pushed (duration measured up to the
    // write) so the record includes its own stage.
    progress(PipelineProgress::StageStarted {
        stage_number: 11,
        stage_name: "Finalize".to_string(),
        estimated_items: None,
    });
    let stage_start = Instant::now();
    let duration_11 = stage_start.elapsed().as_millis() as u64;
    stages.push(StageResult {
        stage_number: 11,
        stage_name: "Finalize".to_string(),
        duration_ms: duration_11,
        status: StageStatus::Ok,
        items_processed: 0,
        warnings: Vec::new(),
    });
    let meta = crate::verification::RebuildMetadata {
        timestamp: Utc::now().to_rfc3339(),
        git_commit: git_commit.clone(),
        mode: match mode {
            IndexMode::Full => "Full".to_string(),
            IndexMode::Incremental => "Incremental".to_string(),
        },
        total_duration_ms: started.elapsed().as_millis() as u64,
        stages: stages
            .iter()
            .map(|s| {
                (
                    format!("{}_{}", s.stage_number, stage_slug(&s.stage_name)),
                    s.duration_ms,
                )
            })
            .collect(),
        entity_count: entities_total,
        edge_count: resolution.as_ref().map_or(0, |s| s.resolved),
        community_count: vreport.community_count,
        embedding_count: vreport.embedding_count,
        schema_table_count: vreport.schema_table_count,
        files_indexed,
        files_changed_incremental: if mode == IndexMode::Incremental {
            Some(files_indexed)
        } else {
            None
        },
        verification_status: vreport.overall_status.as_str().to_string(),
        verification_passed: vreport.passed,
        verification_warnings: vreport.warnings,
        verification_failed: vreport.failed,
    };
    if let Err(e) = crate::verification::write_metadata(writer.connection_mut(), &meta) {
        log::warn!("index metadata write failed: {e}");
        if let Some(last) = stages.last_mut() {
            last.status = StageStatus::Warn;
            last.warnings.push(format!("metadata write failed: {e}"));
        }
    }
    let final_warnings = stages.last().map_or_else(Vec::new, |s| s.warnings.clone());
    progress(PipelineProgress::StageCompleted {
        stage_number: 11,
        stage_name: "Finalize".to_string(),
        duration_ms: duration_11,
        items_processed: 0,
        warnings: final_warnings,
        errors: Vec::new(),
    });
    progress(PipelineProgress::PipelineCompleted {
        total_duration_ms: started.elapsed().as_millis() as u64,
        entities: entities_total,
        edges: resolution.as_ref().map_or(0, |s| s.resolved),
        communities: vreport.community_count,
        embeddings: vreport.embedding_count,
    });

    Ok(IndexResult {
        files_scanned: report.items_len
            + report.walk_stats.skipped_unsupported
            + report.walk_stats.skipped_lockfile
            + report.walk_stats.skipped_large
            + report.walk_stats.skipped_empty
            + report.walk_stats.skipped_generated,
        files_skipped_unchanged: report.skipped_unchanged,
        files_indexed,
        files_skipped_unsupported: report.walk_stats.skipped_unsupported
            + report.walk_stats.skipped_lockfile,
        files_skipped_error: report.skipped_error + worker_failed,
        entities_extracted: entities_total,
        edges_extracted: edges_total,
        duration_ms: started.elapsed().as_millis() as u64,
        git_commit,
        entities_per_language: per_language,
        resolution,
        bm25,
        embeddings,
        communities,
        schema,
        stages,
        verification: Some(vreport),
    })
}

/// Build the SAMI schema graph after a run (sub-phase 1.10).
/// Failures are logged and reported as `None` — the code index is
/// complete without the schema graph.
fn sami_step(
    conn: &rusqlite::Connection,
    root: &Path,
    git_commit: &str,
) -> Option<crate::sami::SchemaStats> {
    let started = Instant::now();
    match crate::sami::build_schema_graph(root, conn, git_commit) {
        Ok(stats) => {
            log::info!(
                "sami: {} tables, {} columns, {} migrations in {:?}",
                stats.tables,
                stats.columns,
                stats.migrations,
                started.elapsed()
            );
            Some(stats)
        }
        Err(e) => {
            log::warn!("sami schema build failed: {e}");
            None
        }
    }
}

/// Maintain the Tantivy BM25 index after a run (sub-phase 1.4):
/// Full/rebuilt → repopulate from `code_entities`; Incremental →
/// refresh only queued files. Failures are logged and reported as
/// `None` — the SQLite index is complete without BM25, and the next
/// rebuild self-heals via the schema-hash/open lifecycle.
fn bm25_step(
    root: &Path,
    conn: &rusqlite::Connection,
    mode: IndexMode,
    queued_files: &[String],
) -> Option<crate::search::Bm25Stats> {
    let dir = root.join(crate::SEARCH_INDEX_REL_PATH);
    let (svc, rebuilt) = match crate::search::SearchService::open_or_create(&dir, conn) {
        Ok(pair) => pair,
        Err(e) => {
            // Corruption recovery (sub-phase 1.12): wipe the index
            // directory and retry once from scratch.
            log::warn!("BM25 index open failed ({e}); deleting and retrying once");
            let _ = std::fs::remove_dir_all(&dir);
            match crate::search::SearchService::open_or_create(&dir, conn) {
                Ok(pair) => pair,
                Err(e2) => {
                    log::warn!("BM25 index retry failed: {e2}");
                    return None;
                }
            }
        }
    };
    let result = if rebuilt || mode == IndexMode::Full {
        svc.populate_full(conn)
    } else if queued_files.is_empty() {
        Ok(svc.num_docs())
    } else {
        svc.update_files(conn, queued_files).map(|_| svc.num_docs())
    };
    match result {
        Ok(documents) => Some(crate::search::Bm25Stats { documents, rebuilt }),
        Err(e) => {
            log::warn!("BM25 index update failed: {e}");
            None
        }
    }
}

/// Run the semantic embedding pass after a successful index write
/// (sub-phase 1.5). Failures are logged and reported as `None` — stale
/// entities simply stay queued for the next run.
fn embedding_step(
    conn: &rusqlite::Connection,
    service: &crate::embed::EmbeddingService,
) -> Option<crate::embed::EmbeddingStats> {
    match crate::embed::run_embedding_pass(conn, &*service.provider, service.batch_size, usize::MAX)
    {
        Ok(pass) => {
            let coverage_pct = crate::embed::status_snapshot(conn)
                .map(|s| s.coverage_pct())
                .unwrap_or(0.0);
            Some(crate::embed::EmbeddingStats {
                model_name: service.provider.model_name().to_string(),
                embedded: pass.embedded,
                invalid_skipped: pass.invalid_skipped,
                failed_batches: pass.failed_batches,
                duration_ms: pass.duration_ms,
                coverage_pct,
            })
        }
        Err(e) => {
            log::warn!("semantic embedding pass failed: {e}");
            None
        }
    }
}

/// Sub-phase 1.7: Louvain community detection step. Runs the full
/// detection + writeback; any failure is logged and degrades to "no
/// community data this run" (coherence/filter features simply see the
/// previous — or empty — assignments), never failing the index run.
fn louvain_step(
    conn: &rusqlite::Connection,
    root: &Path,
    resolution: f32,
) -> Option<crate::louvain::CommunityStats> {
    let started = Instant::now();
    let git_commit = detector::head_commit(root);
    match crate::louvain::run_detection(conn, resolution, &git_commit) {
        Ok(mut stats) => {
            stats.duration_ms = started.elapsed().as_millis() as u64;
            Some(stats)
        }
        Err(e) => {
            log::warn!("community detection failed: {e}");
            None
        }
    }
}

/// Session-start decision: empty cache → Full; HEAD moved → Incremental;
/// otherwise the index is current.
pub fn needed_mode(cache_empty: bool, last_commit: Option<&str>, head: &str) -> Option<IndexMode> {
    if cache_empty {
        Some(IndexMode::Full)
    } else if last_commit.is_some_and(|c| c != head) {
        Some(IndexMode::Incremental)
    } else {
        None
    }
}

/// Run a reindex only when `needed_mode` says one is due.
/// Returns `Ok(None)` when the index is already current.
#[allow(clippy::too_many_arguments)]
pub fn maybe_reindex(
    root: &Path,
    conn: rusqlite::Connection,
    workers: usize,
    run_schema: bool,
    knowledge_config: &agent_core::config::KnowledgeConfig,
    progress: Arc<dyn Fn(PipelineProgress) + Send + Sync>,
    embedding: Option<&crate::embed::EmbeddingService>,
    louvain_resolution: Option<f32>,
) -> Result<Option<IndexResult>, AgentError> {
    let head = detector::head_commit(root);
    let mut writer = BatchWriter::new(conn);
    // Last indexed commit: Stage-11 metadata record first, then the
    // file-cache fallback (sub-phase 1.12 session-start wiring).
    let meta_commit =
        crate::verification::read_metadata(writer.connection_mut()).map(|m| m.git_commit);
    let cache = writer
        .load_all_cache()
        .map_err(|e| internal(format!("load file cache: {e}")))?;
    let last_commit = meta_commit.or_else(|| cache.values().next().map(|c| c.git_commit.clone()));
    let Some(mode) = needed_mode(cache.is_empty(), last_commit.as_deref(), &head) else {
        return Ok(None);
    };
    run_index(
        root,
        writer.into_connection(),
        mode,
        workers,
        &[],
        embedding,
        louvain_resolution,
        run_schema,
        knowledge_config,
        progress,
    )
    .map(Some)
}

/// Drain a watcher reindex queue (sub-phase 1.9): dedupe the queued
/// paths; an empty queue is a no-op (`Ok(None)`); otherwise exactly
/// one Incremental `run_index` re-walks the tree — the queue is a
/// trigger signal, and per-file state in `file_index_cache` decides
/// what actually re-parses. A burst (e.g. a git checkout touching
/// many files) therefore costs one incremental pass, not one per
/// debounced event. No async pipeline/cancellation in 1.9.
#[allow(clippy::too_many_arguments)]
pub fn drain_reindex_queue(
    root: &Path,
    conn: rusqlite::Connection,
    paths: &[PathBuf],
    workers: usize,
    run_schema: bool,
    knowledge_config: &agent_core::config::KnowledgeConfig,
    progress: Arc<dyn Fn(PipelineProgress) + Send + Sync>,
    embedding: Option<&crate::embed::EmbeddingService>,
    louvain_resolution: Option<f32>,
) -> Result<Option<IndexResult>, AgentError> {
    let mut seen = std::collections::HashSet::new();
    let deduped: Vec<&PathBuf> = paths.iter().filter(|p| seen.insert((*p).clone())).collect();
    if deduped.is_empty() {
        return Ok(None);
    }
    run_index(
        root,
        conn,
        IndexMode::Incremental,
        workers,
        &[],
        embedding,
        louvain_resolution,
        run_schema,
        knowledge_config,
        progress,
    )
    .map(Some)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn needed_mode_rules() {
        assert_eq!(needed_mode(true, None, "h"), Some(IndexMode::Full));
        assert_eq!(
            needed_mode(false, Some("old"), "new"),
            Some(IndexMode::Incremental)
        );
        assert_eq!(needed_mode(false, Some("h"), "h"), None);
    }
}
