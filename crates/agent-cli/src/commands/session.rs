use agent_core::config;
use agent_core::db;
use agent_core::types::{AgentError, CompletionEvidence, Phase};
use clap::{Args, Subcommand};
use rusqlite::types::ValueRef;
use rusqlite::Connection;

use super::run::{criteria_label, latest_commit_hashes, load_completion_evidence, StartPhase};
use super::session_list::{self, ListArgs};
use crate::cli::GlobalArgs;
use crate::output::Output;

const LONG_ABOUT: &str = "Inspect and manage agent sessions.\n\n\
Examples:\n  \
agent session list\n  \
agent session show 1b2c3d4e\n  \
agent session resume last";

#[derive(Debug, Args)]
#[command(long_about = LONG_ABOUT)]
pub struct SessionArgs {
    #[command(subcommand)]
    pub command: SessionCommand,
}

#[derive(Debug, Subcommand)]
pub enum SessionCommand {
    /// List sessions, most recent first.
    List(ListArgs),
    /// Show details for one session.
    Show(ShowArgs),
    /// Resume a HALTED session (wrapper for `agent run --resume`).
    Resume(ResumeArgs),
    /// Delete a session and its data.
    Delete(DeleteArgs),
}

const SHOW_ABOUT: &str = "Show full details for one session.\n\n\
Examples:\n  \
agent session show 1b2c3d4e\n  \
agent session show 1b2c3d4e --json --full-trace";

#[derive(Debug, Args)]
#[command(long_about = SHOW_ABOUT)]
pub struct ShowArgs {
    /// Full UUID or unique prefix.
    #[arg(value_name = "SESSION_ID")]
    pub session_id: String,

    /// Show the complete action trace instead of the last 20 entries.
    #[arg(long)]
    pub full_trace: bool,

    /// Output the full session record as JSON.
    #[arg(long)]
    pub json: bool,
}

const RESUME_ABOUT: &str = "Resume a HALTED session.\n\n\
The id `last` picks the most recently halted session.\n\n\
Examples:\n  \
agent session resume last\n  \
agent session resume 1b2c3d4e --phase execute";

#[derive(Debug, Args)]
#[command(long_about = RESUME_ABOUT)]
pub struct ResumeArgs {
    /// Session id or `last`.
    #[arg(value_name = "SESSION_ID")]
    pub session_id: String,

    /// Force a model tier for the whole session.
    #[arg(long, value_name = "TIER", value_parser = clap::value_parser!(u8).range(1..=3))]
    pub model_tier_override: Option<u8>,

    /// Run ORIENT and PLAN, then stop without edits.
    #[arg(long)]
    pub dry_run: bool,

    /// Resume from this phase.
    #[arg(long, value_enum)]
    pub phase: Option<StartPhase>,

    /// Limit the EXECUTE phase to N turns (1-100).
    #[arg(long, value_name = "N", value_parser = clap::value_parser!(u8).range(1..=100))]
    pub max_turns: Option<u8>,

    /// Skip the changed-file confirmation prompt.
    #[arg(long)]
    pub force: bool,

    /// Token budget for the resumed session.
    #[arg(long, value_name = "TOKENS")]
    pub budget_override: Option<u32>,

    /// Restart the session from this phase instead of the checkpoint.
    #[arg(long, value_enum)]
    pub restart_phase: Option<StartPhase>,
}

const DELETE_ABOUT: &str = "Delete a session and all session-scoped data.\n\n\
Examples:\n  \
agent session delete 1b2c3d4e\n  \
agent session delete all --status FAILED --force";

#[derive(Debug, Args)]
#[command(long_about = DELETE_ABOUT)]
pub struct DeleteArgs {
    /// Session id or `all`.
    #[arg(value_name = "SESSION_ID")]
    pub target: String,

    /// Filter for `all` by status. Repeat for more statuses.
    #[arg(long = "status", value_name = "STATUS")]
    pub statuses: Vec<String>,

    /// Skip the confirmation prompt.
    #[arg(long)]
    pub force: bool,
}

pub fn execute(args: SessionArgs, global: GlobalArgs) -> Result<(), AgentError> {
    let output = Output::from_global(&global);
    match args.command {
        SessionCommand::List(list) => session_list::execute(list, &global, &output),
        SessionCommand::Show(show) => show_session(&show, &global, &output),
        SessionCommand::Resume(resume) => {
            let loaded = config::load_project(
                &global.resolved_project_root,
                cfg!(feature = "browser"),
                config::axe_in_path(),
            )
            .map_err(|e| AgentError::Config {
                message: e.to_string(),
                field: None,
            })?;
            for warning in &loaded.warnings {
                output.warn(warning);
            }
            let request = super::resume_run::ResumeRequest {
                session_ref: resume.session_id.clone(),
                force: resume.force,
                budget_override: resume.budget_override,
                restart_phase: resume
                    .restart_phase
                    .map(Phase::from)
                    .or_else(|| resume.phase.map(Phase::from)),
                dry_run: resume.dry_run,
                max_turns: resume.max_turns,
                model_tier_override: resume.model_tier_override,
            };
            super::resume_run::execute(request, &global, &loaded.config)
        }
        SessionCommand::Delete(delete) => {
            output.debug(&format!(
                "delete target={} force={} statuses={:?}",
                delete.target, delete.force, delete.statuses
            ));
            output.line(&format!(
                "Session delete for '{}'. Implementation pending Phase 3.",
                delete.target
            ));
            Ok(())
        }
    }
}

fn value_ref_to_json(value: ValueRef<'_>) -> serde_json::Value {
    match value {
        ValueRef::Null => serde_json::Value::Null,
        ValueRef::Integer(i) => serde_json::json!(i),
        ValueRef::Real(r) => serde_json::json!(r),
        ValueRef::Text(b) => serde_json::Value::String(String::from_utf8_lossy(b).into_owned()),
        ValueRef::Blob(b) => serde_json::json!(String::from_utf8_lossy(b).into_owned()),
    }
}

fn db_err(message: String) -> AgentError {
    AgentError::Database {
        message,
        query: None,
    }
}

/// Resolve a full or unique-prefix session id to the sessions row
/// as a JSON object (column name -> value).
fn resolve_session(
    conn: &Connection,
    id_or_prefix: &str,
) -> Result<(String, serde_json::Value), AgentError> {
    let mut stmt = conn
        .prepare("SELECT * FROM sessions WHERE session_id LIKE ?1 ORDER BY created_at DESC")
        .map_err(|e| db_err(e.to_string()))?;
    let pattern = format!("{id_or_prefix}%");
    let columns: Vec<String> = stmt.column_names().iter().map(|c| c.to_string()).collect();
    let rows: Vec<serde_json::Value> = stmt
        .query_map(rusqlite::params![pattern], |row| {
            let mut obj = serde_json::Map::new();
            for (i, col) in columns.iter().enumerate() {
                obj.insert(col.clone(), value_ref_to_json(row.get_ref(i)?));
            }
            Ok(serde_json::Value::Object(obj))
        })
        .map_err(|e| db_err(e.to_string()))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| db_err(e.to_string()))?;
    let exact = rows
        .iter()
        .find(|r| r.get("session_id").and_then(serde_json::Value::as_str) == Some(id_or_prefix));
    let picked = match exact {
        Some(row) => row.clone(),
        None => match rows.first() {
            Some(row) if rows.len() == 1 => row.clone(),
            Some(_) => {
                return Err(AgentError::Validation {
                    message: format!(
                        "session prefix '{id_or_prefix}' is ambiguous ({} matches)",
                        rows.len()
                    ),
                    findings: Vec::new(),
                });
            }
            None => {
                return Err(AgentError::Validation {
                    message: format!("no session matches '{id_or_prefix}'"),
                    findings: Vec::new(),
                });
            }
        },
    };
    let id = picked
        .get("session_id")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default()
        .to_string();
    Ok((id, picked))
}

/// Phase progression from PHASE_TRANSITION rows: turns spent in
/// each visited phase, in visit order, plus the final phase.
fn phase_progression(conn: &Connection, session_id: &str) -> Vec<serde_json::Value> {
    let mut phases: Vec<serde_json::Value> = Vec::new();
    let mut stmt = match conn.prepare(
        "SELECT payload FROM action_trace \
         WHERE session_id = ?1 AND action_type = 'PHASE_TRANSITION' ORDER BY rowid",
    ) {
        Ok(s) => s,
        Err(_) => return phases,
    };
    let payloads: Vec<String> = stmt
        .query_map(rusqlite::params![session_id], |row| {
            row.get::<_, Option<String>>(0)
        })
        .map_or_else(
            |_| Vec::new(),
            |rows| rows.filter_map(Result::ok).flatten().collect(),
        );
    let phase_name = |value: &serde_json::Value| -> String {
        match value {
            serde_json::Value::String(s) => s.clone(),
            other => other.to_string().trim_matches('"').to_string(),
        }
    };
    for payload in &payloads {
        let Ok(value) = serde_json::from_str::<serde_json::Value>(payload) else {
            continue;
        };
        let from = value.get("from_phase").map_or_else(String::new, phase_name);
        let turns = value
            .get("turns_in_from_phase")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(0);
        if let Some(existing) = phases
            .iter_mut()
            .find(|p| p.get("phase").and_then(serde_json::Value::as_str) == Some(from.as_str()))
        {
            let total = existing
                .get("turns")
                .and_then(serde_json::Value::as_u64)
                .unwrap_or(0)
                + turns;
            existing["turns"] = serde_json::json!(total);
        } else {
            phases.push(serde_json::json!({"phase": from, "turns": turns}));
        }
    }
    phases
}

fn show_session(show: &ShowArgs, global: &GlobalArgs, output: &Output) -> Result<(), AgentError> {
    let root = &global.resolved_project_root;
    let loaded = config::load_project(root, cfg!(feature = "browser"), config::axe_in_path())
        .map_err(|e| AgentError::Config {
            message: e.to_string(),
            field: None,
        })?;
    for warning in &loaded.warnings {
        output.warn(warning);
    }
    let (conn, _path) = db::open_project(root).map_err(|e| db_err(e.to_string()))?;
    super::session_list::detect_orphans(&conn, output);
    let (session_id, session_json) = resolve_session(&conn, &show.session_id)?;
    let phases = phase_progression(&conn, &session_id);
    let evidence: Option<CompletionEvidence> = load_completion_evidence(&conn, &session_id);
    let evidence_json: Option<serde_json::Value> = evidence
        .as_ref()
        .and_then(|ev| serde_json::to_value(ev).ok());
    let commits = latest_commit_hashes(&conn, &session_id);

    if show.json {
        let payload = serde_json::json!({
            "session": session_json,
            "phases": phases,
            "evidence": evidence_json,
            "commits": commits,
        });
        output.line(&payload.to_string());
        return Ok(());
    }

    let text = |key: &str| -> String {
        session_json
            .get(key)
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_string()
    };
    let number = |key: &str| -> u64 {
        session_json
            .get(key)
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(0)
    };
    output.line(&format!("Session {session_id}"));
    output.line(&format!(
        "Status: {}  Phase: {}  Turns: {}  Tokens: {}",
        text("status"),
        text("phase"),
        number("total_turns"),
        number("tokens_used")
    ));
    if !phases.is_empty() {
        output.line("Phase progression:");
        for phase in &phases {
            let name = phase
                .get("phase")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("?");
            let turns = phase
                .get("turns")
                .and_then(serde_json::Value::as_u64)
                .unwrap_or(0);
            output.line(&format!("  {name}: {turns} turns"));
        }
    }
    if let Some(ev) = &evidence {
        output.line("DDE verification:");
        let dde = &ev.dde_criteria;
        for (name, result) in [
            ("ENTITY_EDITED", &dde.entity_edited),
            ("CALLER_UPDATED", &dde.caller_updated),
            ("TESTS_PASS", &dde.tests_pass),
            ("LINT_PASS", &dde.lint_pass),
            ("ALL_NODES_COMPLETE", &dde.all_nodes_complete),
        ] {
            output.line(&format!("  {name}: {}", criteria_label(result)));
        }
        output.line(&format!("Verdict: {:?}", ev.verdict));
        if !ev.files_modified.is_empty() {
            output.line(&format!(
                "Files modified: {}",
                ev.files_modified
                    .iter()
                    .map(|p| p.display().to_string())
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
        if !ev.blocking_reasons.is_empty() {
            output.line(&format!(
                "Blocking reasons: {}",
                ev.blocking_reasons.join("; ")
            ));
        }
        output.line(&format!("Summary: {}", ev.summary));
    }
    if !commits.is_empty() {
        output.line(&format!("Commits: {}", commits.join(", ")));
    }
    if show.full_trace {
        print_trace(&conn, &session_id, usize::MAX, output);
    } else {
        print_trace(&conn, &session_id, 20, output);
    }
    Ok(())
}

fn print_trace(conn: &Connection, session_id: &str, limit: usize, output: &Output) {
    let Ok(mut stmt) = conn.prepare(
        "SELECT action_type, phase FROM action_trace \
         WHERE session_id = ?1 ORDER BY rowid DESC LIMIT ?2",
    ) else {
        return;
    };
    let Ok(rows) = stmt.query_map(
        rusqlite::params![session_id, i64::try_from(limit).unwrap_or(i64::MAX)],
        |row| Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?)),
    ) else {
        return;
    };
    let mut entries: Vec<(String, Option<String>)> = rows.filter_map(Result::ok).collect();
    entries.reverse();
    if entries.is_empty() {
        return;
    }
    output.line("Recent trace:");
    for (action_type, phase) in entries {
        match phase {
            Some(phase) if !phase.is_empty() => {
                output.line(&format!("  {action_type} ({phase})"));
            }
            _ => output.line(&format!("  {action_type}")),
        }
    }
}
