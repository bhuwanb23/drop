//! Knowledge Layer: parsing, search, graph, and schema indexing.
//!
//! Built in Phase 1.

use std::path::Path;

use agent_core::types::AgentError;

pub use agent_core::config::{MODELS_REL_PATH, SEARCH_INDEX_REL_PATH};

pub mod extract;
pub mod parser;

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
}

/// Entry point for `agent index rebuild`.
///
/// Phase 0 stub: returns a typed not-yet-implemented error naming the
/// sub-phase that fills it in (Phase 1.12). The CLI already calls this
/// function, so the real implementation needs no CLI changes.
pub fn rebuild_index(_root: &Path, _options: &RebuildOptions) -> Result<IndexStats, AgentError> {
    Err(AgentError::Internal {
        message: "knowledge index rebuild is not implemented yet (Phase 1.12)".into(),
        context: Some("knowledge::rebuild_index".into()),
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
    fn rebuild_index_stub_names_phase_1_12() {
        let err =
            super::rebuild_index(std::path::Path::new("."), &super::RebuildOptions::default())
                .unwrap_err();
        assert!(
            err.to_string().contains("Phase 1.12"),
            "stub error should name its sub-phase: {err}"
        );
    }
}
