//! Knowledge Layer: parsing, search, graph, and schema indexing.
//!
//! Built in Phase 1.

pub use agent_core::config::{MODELS_REL_PATH, SEARCH_INDEX_REL_PATH};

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
}
