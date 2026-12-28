//! Git tools (sub-phase 3.3) over the `git2` crate: status and
//! diff are read-only; commit stages only the files this session
//! edited (from the action trace) with no GDES message/branch
//! gates (Phase 11).

use std::path::Path;

use agent_core::types::SessionId;
use git2::{DiffFormat, Repository, StatusOptions};
use serde_json::{json, Value};
use tools::{Tool, ToolContext, ToolError, ToolOutput};

use super::{arg_bool, arg_str, error_output, json_output, ToolServices};

fn open_repo(root: &Path) -> Result<Repository, String> {
    Repository::discover(root).map_err(|e| format!("not a git repository: {e}"))
}

const GIT_STATUS: &str = "git_status";

pub struct GitStatusTool;

impl Tool for GitStatusTool {
    fn name(&self) -> &str {
        GIT_STATUS
    }

    fn execute(&self, _arguments: &Value, ctx: &ToolContext) -> Result<ToolOutput, ToolError> {
        let repo = match open_repo(&ctx.project_root) {
            Ok(repo) => repo,
            Err(message) => return Ok(error_output(GIT_STATUS, "not_a_repository", message, None)),
        };
        let mut options = StatusOptions::new();
        options.include_untracked(true).recurse_untracked_dirs(true);
        let statuses = match repo.statuses(Some(&mut options)) {
            Ok(statuses) => statuses,
            Err(error) => return Err(ToolError::execution(error.to_string())),
        };
        let (mut staged, mut unstaged, mut untracked) = (Vec::new(), Vec::new(), Vec::new());
        for entry in statuses.iter() {
            let Some(path) = entry.path() else { continue };
            let status = entry.status();
            if status.is_index_new()
                || status.is_index_modified()
                || status.is_index_deleted()
                || status.is_index_renamed()
                || status.is_index_typechange()
            {
                staged.push(path.to_string());
            }
            if status.is_wt_new() {
                untracked.push(path.to_string());
            } else if status.is_wt_modified()
                || status.is_wt_deleted()
                || status.is_wt_renamed()
                || status.is_wt_typechange()
            {
                unstaged.push(path.to_string());
            }
        }
        let branch = repo
            .head()
            .ok()
            .and_then(|head| head.shorthand().map(str::to_string));
        Ok(json_output(
            GIT_STATUS,
            json!({
                "branch": branch,
                "staged": staged,
                "unstaged": unstaged,
                "untracked": untracked,
            }),
        ))
    }
}

const GIT_DIFF: &str = "git_diff";
/// Patch text cap in the tool result (chars, head-keep).
const DIFF_CAP_CHARS: usize = 65_536;

pub struct GitDiffTool;

impl Tool for GitDiffTool {
    fn name(&self) -> &str {
        GIT_DIFF
    }

    fn execute(&self, arguments: &Value, ctx: &ToolContext) -> Result<ToolOutput, ToolError> {
        let repo = match open_repo(&ctx.project_root) {
            Ok(repo) => repo,
            Err(message) => return Ok(error_output(GIT_DIFF, "not_a_repository", message, None)),
        };
        let staged_only = arg_bool(arguments, "staged", false);
        let mut options = git2::DiffOptions::new();
        if let Some(path) = arg_str(arguments, &["path"]) {
            options.pathspec(path);
        }
        let head_tree = repo.head().ok().and_then(|head| head.peel_to_tree().ok());
        let diff = if staged_only {
            let index = repo
                .index()
                .map_err(|e| ToolError::execution(e.to_string()))?;
            repo.diff_tree_to_index(head_tree.as_ref(), Some(&index), Some(&mut options))
        } else {
            repo.diff_tree_to_workdir_with_index(head_tree.as_ref(), Some(&mut options))
        };
        let diff = match diff {
            Ok(diff) => diff,
            Err(error) => return Err(ToolError::execution(error.to_string())),
        };
        let stats = diff.stats().ok();
        let mut patch = String::new();
        let _ = diff.print(DiffFormat::Patch, |_delta, _hunk, line| {
            patch.push_str(&String::from_utf8_lossy(line.content()));
            true
        });
        let truncated = patch.chars().count() > DIFF_CAP_CHARS;
        if truncated {
            patch = patch.chars().take(DIFF_CAP_CHARS).collect();
        }
        Ok(json_output(
            GIT_DIFF,
            json!({
                "diff": patch,
                "files_changed": stats.as_ref().map_or(0, |s| s.files_changed()),
                "insertions": stats.as_ref().map_or(0, |s| s.insertions()),
                "deletions": stats.as_ref().map_or(0, |s| s.deletions()),
                "truncated": truncated,
            }),
        ))
    }
}

const GIT_COMMIT: &str = "git_commit";

pub struct GitCommitTool {
    services: ToolServices,
}

impl GitCommitTool {
    pub fn new(services: ToolServices) -> Self {
        Self { services }
    }
}

/// Paths this session edited/created, from TOOL_CALL trace rows
/// (guide: stage the agent's own edit list, nothing else).
fn trace_edited_paths(services: &ToolServices, session_id: &SessionId) -> Vec<String> {
    let conn = services.lock_conn();
    let Ok(mut stmt) = conn.prepare(
        "SELECT tool_input FROM action_trace \
         WHERE session_id = ?1 AND tool_name IN ('edit_file', 'create_file') \
         AND action_type = 'TOOL_CALL' ORDER BY rowid",
    ) else {
        return Vec::new();
    };
    let Ok(rows) = stmt.query_map(rusqlite::params![session_id.to_string()], |row| {
        row.get::<_, Option<String>>(0)
    }) else {
        return Vec::new();
    };
    let mut paths: Vec<String> = Vec::new();
    for row in rows.flatten() {
        let Some(text) = row else { continue };
        let Ok(value) = serde_json::from_str::<Value>(&text) else {
            continue;
        };
        if let Some(path) = arg_str(&value, &["path", "file_path"]) {
            let path = path.to_string();
            if !paths.contains(&path) {
                paths.push(path);
            }
        }
    }
    paths
}

impl Tool for GitCommitTool {
    fn name(&self) -> &str {
        GIT_COMMIT
    }

    fn execute(&self, arguments: &Value, ctx: &ToolContext) -> Result<ToolOutput, ToolError> {
        let Some(message) = arg_str(arguments, &["message"]) else {
            return Ok(error_output(
                GIT_COMMIT,
                "validation",
                "git_commit requires a 'message' argument",
                None,
            ));
        };
        let repo = match open_repo(&ctx.project_root) {
            Ok(repo) => repo,
            Err(message) => return Ok(error_output(GIT_COMMIT, "not_a_repository", message, None)),
        };
        let mut to_stage = trace_edited_paths(&self.services, &ctx.session_id);
        if to_stage.is_empty() {
            // Fallback: modified tracked files from status.
            let mut options = StatusOptions::new();
            options.include_untracked(false);
            if let Ok(statuses) = repo.statuses(Some(&mut options)) {
                for entry in statuses.iter() {
                    if entry.status().is_wt_modified() || entry.status().is_wt_deleted() {
                        if let Some(path) = entry.path() {
                            to_stage.push(path.to_string());
                        }
                    }
                }
            }
        }
        let mut index = repo
            .index()
            .map_err(|e| ToolError::execution(e.to_string()))?;
        for rel in &to_stage {
            let _ = index.add_path(Path::new(rel));
        }
        index
            .write()
            .map_err(|e| ToolError::execution(e.to_string()))?;
        let tree_oid = index
            .write_tree()
            .map_err(|e| ToolError::execution(e.to_string()))?;
        let tree = repo
            .find_tree(tree_oid)
            .map_err(|e| ToolError::execution(e.to_string()))?;
        let parent = repo.head().ok().and_then(|head| head.peel_to_commit().ok());
        if let Some(parent) = &parent {
            if parent.tree_id() == tree_oid {
                return Ok(error_output(
                    GIT_COMMIT,
                    "nothing_to_commit",
                    "No staged changes beyond HEAD",
                    None,
                ));
            }
        }
        let signature = repo
            .signature()
            .or_else(|_| git2::Signature::now("agent", "agent@drop"))
            .map_err(|e| ToolError::execution(e.to_string()))?;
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
            .map_err(|e| ToolError::execution(e.to_string()))?;
        Ok(json_output(
            GIT_COMMIT,
            json!({"success": true, "commit_hash": oid.to_string()}),
        ))
    }
}
