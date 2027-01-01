//! Knowledge Layer: parsing, search, graph, and schema indexing.
//!
//! Built in Phase 1.

use std::path::Path;
use std::str::FromStr;
use std::sync::Arc;

use agent_core::types::{AgentError, Language};

pub use agent_core::config::{MODELS_REL_PATH, SEARCH_INDEX_REL_PATH};

pub mod coordinator;
pub mod detector;
pub mod dfpep;
pub mod embed;
pub mod extract;
pub mod gcd;
pub mod gcd_truncate;
pub mod hybrid;
pub mod louvain;
pub mod parser;
pub mod queries;
pub mod read_tools;
pub mod readcache;
pub mod resolve;
pub mod sami;
pub mod search;
pub mod tokenizer;
pub mod verification;
pub mod walker;
pub mod writer;

/// Options for a full index rebuild (`agent index rebuild`).
#[derive(Debug, Clone, Default)]
pub struct RebuildOptions {
    /// Only index these languages (empty = all supported).
    pub languages: Vec<String>,
    /// Number of parallel parsing workers (None = logical CPUs).
    pub workers: Option<u32>,
    /// Skip embedding generation.
    pub no_embeddings: bool,
    /// Skip the SAMI schema-graph stage (sub-phase 1.12).
    pub no_schema: bool,
}

/// Summary returned by a completed index rebuild.
#[derive(Debug, Clone, PartialEq)]
pub struct IndexStats {
    /// Number of code entities written to the index.
    pub entities_indexed: usize,
    /// Number of files actually extracted.
    pub files_indexed: u32,
    /// Wall-clock duration of the run.
    pub duration_ms: u64,
    /// Documents in the BM25 search index after the run (sub-phase 1.4);
    /// `None` when BM25 maintenance failed (rebuild still succeeded).
    pub bm25_documents: Option<u64>,
    /// Embedding model used by the rebuild (sub-phase 1.5); `None` when
    /// embeddings were skipped (`no_embeddings`) or no provider was
    /// available (rebuild still succeeded).
    pub embedding_model: Option<String>,
    /// Entities embedded during the rebuild.
    pub embeddings_written: u32,
    /// Wall-clock duration of the embedding pass, ms.
    pub embedding_duration_ms: u64,
    /// Functional communities detected (sub-phase 1.7); `None` when
    /// detection was skipped or failed.
    pub communities_detected: Option<u32>,
    /// Entities assigned to the isolated pseudo-community (0).
    pub isolated_entities: Option<u32>,
    /// Overall modularity Q of the detected partition.
    pub community_modularity: Option<f32>,
    /// Stage-10 verification outcome (sub-phase 1.12).
    pub verification_status: Option<String>,
    /// Flattened per-stage warnings (`"stage N name: …"`) for
    /// `--verbose` CLI output (sub-phase 1.12).
    pub stage_warnings: Vec<String>,
}

/// Entry point for `agent index rebuild`: full reindex via the coordinator
/// (sub-phase 1.2). Progress is reported as CI-style lines on stderr.
pub fn rebuild_index(root: &Path, options: &RebuildOptions) -> Result<IndexStats, AgentError> {
    let (conn, _db_path) =
        agent_core::db::open_project(root).map_err(|e| AgentError::Internal {
            message: format!("open database: {e:?}"),
            context: Some("knowledge::rebuild_index".into()),
        })?;
    let languages: Vec<Language> = options
        .languages
        .iter()
        .filter_map(|l| Language::from_str(l).ok())
        .collect();
    let progress = |p: coordinator::PipelineProgress| {
        use coordinator::PipelineProgress;
        match &p {
            PipelineProgress::StageStarted {
                stage_number,
                stage_name,
                ..
            } => {
                eprintln!("agent index rebuild: stage {stage_number} {stage_name} …");
            }
            PipelineProgress::StageProgress {
                items_completed,
                items_total,
                ..
            } => {
                if *items_total > 0 {
                    eprintln!(
                        "agent index rebuild: indexed {items_completed}/{items_total} files ({}%)",
                        *items_completed * 100 / (*items_total).max(1)
                    );
                }
            }
            PipelineProgress::StageCompleted {
                stage_number,
                stage_name,
                duration_ms,
                ..
            } => {
                eprintln!(
                    "agent index rebuild: ✓ stage {stage_number} {stage_name} ({duration_ms} ms)"
                );
            }
            PipelineProgress::StageFailed {
                stage_number,
                error,
                ..
            } => {
                eprintln!("agent index rebuild: ⚠ stage {stage_number} failed: {error}");
            }
            PipelineProgress::PipelineCompleted { .. } => {}
        }
    };
    // Sub-phase 1.5: construct the embedding service unless skipped.
    // Construction probes Ollama and may pull the model / load fastembed;
    // any failure degrades to BM25-only (logged), never failing rebuild.
    let project_config = match agent_core::config::load_project(root, false, false) {
        Ok(loaded) => loaded.config,
        Err(e) => {
            log::warn!("config load failed ({e}); using defaults");
            agent_core::config::Config::default()
        }
    };
    // Sub-phase 1.7: Louvain resolution gamma from project config.
    let louvain_resolution = project_config.knowledge.community_resolution;
    let embedding_service = if options.no_embeddings {
        None
    } else {
        match embed::EmbeddingService::from_config(
            &project_config.ollama,
            project_config.knowledge.embedding_batch_size,
            &agent_core::config::shared_model_cache_dir(),
        ) {
            Ok(service) => Some(service),
            Err(e) => {
                log::warn!("semantic embedding provider unavailable: {e}");
                None
            }
        }
    };
    let result = coordinator::run_index(
        root,
        conn,
        coordinator::IndexMode::Full,
        options.workers.unwrap_or(0) as usize,
        &languages,
        embedding_service.as_ref(),
        Some(louvain_resolution),
        !options.no_schema,
        &project_config.knowledge,
        Arc::new(progress),
    )?;
    Ok(IndexStats {
        entities_indexed: result.entities_extracted as usize,
        files_indexed: result.files_indexed,
        duration_ms: result.duration_ms,
        bm25_documents: result.bm25.map(|b| b.documents),
        embedding_model: result.embeddings.as_ref().map(|e| e.model_name.clone()),
        embeddings_written: result.embeddings.as_ref().map_or(0, |e| e.embedded),
        embedding_duration_ms: result.embeddings.as_ref().map_or(0, |e| e.duration_ms),
        communities_detected: result.communities.as_ref().map(|c| c.communities),
        isolated_entities: result.communities.as_ref().map(|c| c.isolated_entities),
        community_modularity: result.communities.as_ref().map(|c| c.modularity),
        verification_status: result
            .verification
            .as_ref()
            .map(|v| v.overall_status.as_str().to_string()),
        stage_warnings: result
            .stages
            .iter()
            .flat_map(|s| {
                s.warnings
                    .iter()
                    .map(move |w| format!("stage {} {}: {w}", s.stage_number, s.stage_name))
            })
            .collect(),
    })
}

/// Counts removed by [`clear_index_data`] (sub-phase 1.12).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ClearReport {
    pub entities_removed: usize,
    pub edges_removed: usize,
    pub embeddings_removed: usize,
    pub communities_removed: usize,
    pub dfpep_rows_removed: usize,
    pub search_dir_removed: bool,
}

/// Delete all knowledge-graph index data (guide `index clear`,
/// sub-phase 1.12): code entities/edges/embeddings, the file
/// cache, raw edge stubs, functional communities, and the DFPEP
/// cache (deviation from the guide's table list — stale entity
/// ids would corrupt it), plus the BM25 search directory.
/// Schema-graph tables (`schema_*`) and all other application
/// data are preserved.
pub fn clear_index_data(
    conn: &mut rusqlite::Connection,
    search_index_dir: &Path,
) -> Result<ClearReport, AgentError> {
    let internal = |e: rusqlite::Error| AgentError::Internal {
        message: format!("clear index data: {e}"),
        context: Some("knowledge::clear_index_data".into()),
    };
    let tx = conn.transaction().map_err(internal)?;
    // Child tables first (FK order), then entities/communities.
    let edges_removed = tx
        .execute("DELETE FROM entity_edges", [])
        .map_err(internal)?;
    let embeddings_removed = tx
        .execute("DELETE FROM entity_embeddings", [])
        .map_err(internal)?;
    let dfpep_rows_removed = tx
        .execute("DELETE FROM dfpep_cache", [])
        .map_err(internal)?;
    tx.execute("DELETE FROM unresolved_edges", [])
        .map_err(internal)?;
    tx.execute("DELETE FROM file_index_cache", [])
        .map_err(internal)?;
    let entities_removed = tx
        .execute("DELETE FROM code_entities", [])
        .map_err(internal)?;
    let communities_removed = tx
        .execute("DELETE FROM communities", [])
        .map_err(internal)?;
    tx.execute(
        "UPDATE _schema_meta SET index_metadata = NULL WHERE id = 1",
        [],
    )
    .map_err(internal)?;
    tx.commit().map_err(internal)?;

    let search_dir_removed = match std::fs::remove_dir_all(search_index_dir) {
        Ok(()) => true,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
        Err(e) => {
            log::warn!("could not remove search index dir {search_index_dir:?}: {e}");
            false
        }
    };
    Ok(ClearReport {
        entities_removed,
        edges_removed,
        embeddings_removed,
        communities_removed,
        dfpep_rows_removed,
        search_dir_removed,
    })
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;

    fn temp_project(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "knowledge-walk-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(dir.join(".git")).unwrap();
        fs::create_dir_all(dir.join("target")).unwrap();
        fs::create_dir_all(dir.join("src")).unwrap();
        fs::write(dir.join(".git/config"), "").unwrap();
        fs::write(dir.join("target/out.bin"), "").unwrap();
        fs::write(dir.join("src/main.rs"), "fn main() {}").unwrap();
        fs::write(dir.join(".gitignore"), "/target/\n").unwrap();
        dir
    }

    #[test]
    fn ignore_and_walkdir_skip_git_and_target() {
        let dir = temp_project("walk");
        let entries: Vec<PathBuf> = ignore::WalkBuilder::new(&dir)
            .build()
            .filter_map(Result::ok)
            .map(|entry| entry.into_path())
            .take(10)
            .collect();
        assert!(entries.iter().any(|p| p.ends_with("src/main.rs")));
        assert!(entries.iter().all(|p| !p.ends_with(".git/config")));
        assert!(entries.iter().all(|p| !p.ends_with("target/out.bin")));

        let walk_files: Vec<PathBuf> = walkdir::WalkDir::new(&dir)
            .into_iter()
            .filter_map(Result::ok)
            .map(|entry| entry.into_path())
            .filter(|p| p.is_file())
            .collect();
        assert!(walk_files.iter().any(|p| p.ends_with("src/main.rs")));
        fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn rebuild_index_indexes_temp_project() {
        let dir = temp_project("rebuild");
        // Embeddings off: this test covers walking/extraction mechanics,
        // not provider construction (which would download a model).
        let options = super::RebuildOptions {
            no_embeddings: true,
            ..super::RebuildOptions::default()
        };
        let stats = super::rebuild_index(&dir, &options).unwrap();
        assert_eq!(stats.embedding_model, None);
        assert_eq!(stats.embeddings_written, 0);
        assert_eq!(stats.files_indexed, 1);
        assert_eq!(stats.entities_indexed, 1, "fn main() is one entity");
        fs::remove_dir_all(dir).ok();
    }
}
