//! TECCS git checkpoint (4.3): stage only the files the agent
//! edited this session and commit them on the current branch so
//! a high-value state is recoverable with `git checkout <hash>`.
//! Best-effort by contract: every failure mode (no repo, nothing
//! staged, git errors) returns `None` and the caller still writes
//! the SQLite checkpoint. Mirrors the commit pattern in
//! `toolcall/tools/git.rs`.

use std::path::{Path, PathBuf};

/// Commit `edited_files` (project-relative paths) under
/// `project_root` with `message`. Returns the commit hex hash,
/// or `None` when there is nothing new to commit (tree identical
/// to HEAD) or git is unavailable/fails. Never pushes.
pub fn git_checkpoint(
    project_root: &Path,
    edited_files: &[String],
    message: &str,
) -> Option<String> {
    let repo = git2::Repository::discover(project_root).ok()?;
    let workdir = repo.workdir()?.to_path_buf();
    // Index paths are repo-root-relative; translate the project
    // root prefix when the project lives below the repo root.
    let prefix: PathBuf = project_root
        .strip_prefix(&workdir)
        .map(Path::to_path_buf)
        .unwrap_or_default();

    let mut index = repo.index().ok()?;
    for rel in edited_files {
        let candidate = prefix.join(rel);
        // add_path silently fails for missing files; ignore.
        let _ = index.add_path(&candidate);
    }
    index.write().ok()?;
    let tree_oid = index.write_tree().ok()?;
    let parent = repo.head().ok().and_then(|head| head.peel_to_commit().ok());
    if let Some(parent) = &parent {
        if parent.tree_id() == tree_oid {
            return None;
        }
    }
    let signature = repo
        .signature()
        .or_else(|_| git2::Signature::now("agent", "agent@drop"))
        .ok()?;
    let tree = repo.find_tree(tree_oid).ok()?;
    let parents: Vec<&git2::Commit> = parent.iter().collect();
    let oid = repo
        .commit(
            Some("HEAD"),
            &signature,
            &signature,
            message,
            &tree,
            &parents,
        )
        .ok()?;
    Some(oid.to_string())
}
