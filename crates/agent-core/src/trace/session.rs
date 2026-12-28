//! Create a `sessions` row and read basic git metadata.

use std::path::{Path, PathBuf};
use std::process::Command;

use chrono::Utc;

use crate::config::Config;
use crate::types::{AgentError, SessionId};

#[derive(Debug, Clone)]
pub struct SessionInfo {
    pub session_id: SessionId,
    pub task_description: String,
    pub project_root: PathBuf,
    pub git_branch: String,
    pub git_commit: String,
    pub tier1_model: String,
    pub tier2_model: String,
    pub tier3_model: String,
    pub token_budget: u32,
    pub created_at: i64,
}

/// Final tier model names for a new session row (sub-phase 3.1 fix:
/// previously only config overrides were consulted, leaving "unset"
/// for auto-detected assignments).
#[derive(Debug, Clone)]
pub struct SessionTiers {
    /// Tier 1 (ORIENT/VERIFY) model.
    pub tier1_model: String,
    /// Tier 2 (PLAN) model.
    pub tier2_model: String,
    /// Tier 3 (EXECUTE) model.
    pub tier3_model: String,
}

/// Insert a new RUNNING session in ORIENT phase and return its metadata.
pub fn create_session(
    conn: &rusqlite::Connection,
    task_description: &str,
    project_root: &Path,
    config: &Config,
) -> Result<SessionInfo, AgentError> {
    create_session_with_tiers(conn, task_description, project_root, config, None)
}

/// Like [`create_session`], but records the final tier assignment's
/// model names in the session row.
pub fn create_session_with_tiers(
    conn: &rusqlite::Connection,
    task_description: &str,
    project_root: &Path,
    config: &Config,
    tiers: Option<&SessionTiers>,
) -> Result<SessionInfo, AgentError> {
    let session_id = SessionId::new();
    let branch = git_output(project_root, &["rev-parse", "--abbrev-ref", "HEAD"])
        .unwrap_or_else(|| "unknown".into());
    let commit = git_output(project_root, &["rev-parse", "--short", "HEAD"])
        .unwrap_or_else(|| "unknown".into());
    let tier1 = tiers.map_or_else(
        || {
            config
                .ollama
                .tier1_model
                .clone()
                .unwrap_or_else(|| "unset".into())
        },
        |tiers| tiers.tier1_model.clone(),
    );
    let tier2 = tiers.map_or_else(
        || {
            config
                .ollama
                .tier2_model
                .clone()
                .unwrap_or_else(|| "unset".into())
        },
        |tiers| tiers.tier2_model.clone(),
    );
    let tier3 = tiers.map_or_else(
        || {
            config
                .ollama
                .tier3_model
                .clone()
                .unwrap_or_else(|| "unset".into())
        },
        |tiers| tiers.tier3_model.clone(),
    );
    let token_budget = config.budget.moderate_task_tokens;
    let now = Utc::now().timestamp();

    conn.execute(
        "INSERT INTO sessions (
            session_id, task_description, status, phase, token_budget,
            tier1_model, tier2_model, tier3_model, prompt_version, git_branch,
            git_commit, project_root, created_at, updated_at
         ) VALUES (?1, ?2, 'RUNNING', 'ORIENT', ?3, ?4, ?5, ?6, ?11, ?7, ?8, ?9, ?10, ?10)",
        rusqlite::params![
            session_id.to_string(),
            task_description,
            token_budget,
            tier1,
            tier2,
            tier3,
            branch,
            commit,
            project_root.display().to_string(),
            now,
            crate::prompts::CURRENT_PROMPT_VERSION,
        ],
    )
    .map_err(|e| db_err(e.to_string()))?;

    Ok(SessionInfo {
        session_id,
        task_description: task_description.to_string(),
        project_root: project_root.to_path_buf(),
        git_branch: branch,
        git_commit: commit,
        tier1_model: tier1,
        tier2_model: tier2,
        tier3_model: tier3,
        token_budget,
        created_at: now,
    })
}

fn git_output(root: &Path, args: &[&str]) -> Option<String> {
    let out = Command::new("git")
        .current_dir(root)
        .args(args)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (!text.is_empty()).then_some(text)
}

fn db_err(message: String) -> AgentError {
    AgentError::Database {
        message,
        query: None,
    }
}
