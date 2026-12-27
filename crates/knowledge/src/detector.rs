//! Incremental change detector (sub-phase 1.2): SHA-256 file hashes
//! compared against `file_index_cache`, anchored to the git HEAD commit so
//! branch switches always re-extract.

use std::path::Path;

use sha2::{Digest, Sha256};

/// One `file_index_cache` row (hash + commit pair used for comparison).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CachedIndex {
    pub file_hash: String,
    pub git_commit: String,
}

/// SHA-256 hex of the file's raw bytes.
pub fn file_hash(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    format!("{digest:x}")
}

/// Current HEAD commit hash for `root`, or `"unknown"` when the directory
/// is not a git repository (or HEAD is unborn).
pub fn head_commit(root: &Path) -> String {
    match git2::Repository::open(root) {
        Ok(repo) => match repo.head() {
            Ok(head) => match head.target() {
                Some(oid) => oid.to_string(),
                None => "unknown".to_string(),
            },
            Err(_) => "unknown".to_string(),
        },
        Err(_) => "unknown".to_string(),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    Changed,
    Unchanged,
}

/// Classify one file: changed when there is no cache entry, the content
/// hash differs, or the storing commit differs from the current HEAD.
pub fn classify(stored: Option<&CachedIndex>, current_hash: &str, current_commit: &str) -> Change {
    match stored {
        Some(entry) if entry.file_hash == current_hash && entry.git_commit == current_commit => {
            Change::Unchanged
        }
        _ => Change::Changed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(hash: &str, commit: &str) -> CachedIndex {
        CachedIndex {
            file_hash: hash.to_string(),
            git_commit: commit.to_string(),
        }
    }

    #[test]
    fn new_file_is_changed() {
        assert_eq!(classify(None, "abc", "HEAD"), Change::Changed);
    }

    #[test]
    fn unchanged_file_is_skipped() {
        let hash = file_hash(b"fn main() {}");
        assert_eq!(
            classify(Some(&entry(&hash, "HEAD")), &hash, "HEAD"),
            Change::Unchanged
        );
    }

    #[test]
    fn one_byte_change_is_changed() {
        let before = file_hash(b"fn main() { a(); }");
        let after = file_hash(b"fn main() { b(); }");
        assert_eq!(
            classify(Some(&entry(&before, "HEAD")), &after, "HEAD"),
            Change::Changed
        );
    }

    #[test]
    fn new_commit_forces_reprocess_even_when_content_same() {
        let hash = file_hash(b"fn main() {}");
        assert_eq!(
            classify(Some(&entry(&hash, "old")), &hash, "new"),
            Change::Changed
        );
    }
}
