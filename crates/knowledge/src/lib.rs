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
pub mod extract;
pub mod parser;
pub mod queries;
pub mod resolve;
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
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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
    let result = coordinator::run_index(
        root,
        conn,
        coordinator::IndexMode::Full,
        options.workers.unwrap_or(0) as usize,
        &languages,
        Arc::new(progress),
    )?;
    Ok(IndexStats {
        entities_indexed: result.entities_extracted as usize,
        files_indexed: result.files_indexed,
        duration_ms: result.duration_ms,
        bm25_documents: result.bm25.map(|b| b.documents),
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
        let stats = super::rebuild_index(&dir, &super::RebuildOptions::default()).unwrap();
        assert_eq!(stats.files_indexed, 1);
        assert_eq!(stats.entities_indexed, 1, "fn main() is one entity");
        fs::remove_dir_all(dir).ok();
    }
}
