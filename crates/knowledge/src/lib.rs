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
    let progress = |p: coordinator::IndexProgress| {
        if p.total > 0 {
            eprintln!(
                "agent index rebuild: indexed {}/{} files ({}%)",
                p.current,
                p.total,
                p.current * 100 / p.total.max(1)
            );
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
            &root.join(MODELS_REL_PATH),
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
