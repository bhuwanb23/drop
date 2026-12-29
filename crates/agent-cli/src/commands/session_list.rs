use agent_core::config;
use agent_core::db;
use agent_core::types::AgentError;
use chrono::{DateTime, Utc};
use clap::Args;
use rusqlite::types::ValueRef;
use rusqlite::Connection;

use crate::cli::GlobalArgs;
use crate::output::{Color, Output};

const LONG_ABOUT: &str = "List sessions from the local database, most recent first.\n\n\
Examples:\n  \
agent session list\n  \
agent session list --status HALTED --status FAILED\n  \
agent --ci session list --limit 5";

const VALID_STATUSES: [&str; 5] = ["RUNNING", "COMPLETED", "FAILED", "HALTED", "RESUMED"];

#[derive(Debug, Args)]
#[command(long_about = LONG_ABOUT)]
pub struct ListArgs {
    /// Show only the N most recent sessions (1-100).
    #[arg(long, default_value_t = 20, value_parser = clap::value_parser!(u32).range(1..=100), conflicts_with = "all")]
    pub limit: u32,

    /// Filter by status. Repeat for more statuses.
    #[arg(long = "status", value_name = "STATUS")]
    pub statuses: Vec<String>,

    /// Show all sessions, ignoring the limit.
    #[arg(long)]
    pub all: bool,
}

pub fn execute(args: ListArgs, global: &GlobalArgs, output: &Output) -> Result<(), AgentError> {
    let root = &global.resolved_project_root;

    let loaded = config::load_project(root, cfg!(feature = "browser"), config::axe_in_path())
        .map_err(|e| AgentError::Config {
            message: e.to_string(),
            field: None,
        })?;
    for warning in &loaded.warnings {
        output.warn(warning);
    }
    output.debug(&format!(
        "db: {}",
        root.join(db::DEFAULT_DB_REL_PATH).display()
    ));

    let statuses = normalize_statuses(&args.statuses)?;
    let (conn, _path) = db::open_project(root).map_err(|e| AgentError::Database {
        message: e.to_string(),
        query: None,
    })?;
    detect_orphans(&conn, output);

    let mut sql = String::from("SELECT * FROM sessions");
    if !statuses.is_empty() {
        let marks = vec!["?"; statuses.len()].join(", ");
        sql.push_str(&format!(" WHERE status IN ({marks})"));
    }
    sql.push_str(" ORDER BY created_at DESC, rowid DESC");
    let params: Vec<String> = statuses.clone();
    if !args.all {
        sql.push_str(&format!(" LIMIT {}", args.limit));
    }

    let mut stmt = conn.prepare(&sql).map_err(|e| AgentError::Database {
        message: e.to_string(),
        query: Some(sql.clone()),
    })?;
    let columns: Vec<String> = stmt.column_names().iter().map(|s| s.to_string()).collect();
    let rows: Vec<Vec<serde_json::Value>> = stmt
        .query_map(rusqlite::params_from_iter(params.iter()), |row| {
            let mut values = Vec::with_capacity(columns.len());
            for i in 0..columns.len() {
                let v = row.get_ref(i)?;
                values.push(value_ref_to_json(v));
            }
            Ok(values)
        })
        .map_err(|e| AgentError::Database {
            message: e.to_string(),
            query: Some(sql.clone()),
        })?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| AgentError::Database {
            message: e.to_string(),
            query: Some(sql.clone()),
        })?;

    if output.ci {
        let json_rows: Vec<serde_json::Value> = rows
            .iter()
            .map(|values| {
                let mut obj = serde_json::Map::new();
                for (name, value) in columns.iter().zip(values) {
                    obj.insert(name.clone(), value.clone());
                }
                serde_json::Value::Object(obj)
            })
            .collect();
        println!(
            "{}",
            serde_json::to_string_pretty(&json_rows).map_err(|e| AgentError::Internal {
                message: e.to_string(),
                context: Some("session list json".into()),
            })?
        );
        // Hints go to stderr in CI mode so stdout stays pure JSON.
        if let Some(sid) = newest_halted(&conn) {
            let short: String = sid.chars().take(8).collect();
            eprintln!("Resume interrupted session: agent session resume {short}");
            eprintln!("Or:                    agent session resume last");
        }
        return Ok(());
    }

    if rows.is_empty() {
        output.line("No sessions found. Run 'agent run <task>' to start one.");
        return Ok(());
    }

    let idx = |name: &str| columns.iter().position(|c| c == name);
    let table_result = print_table(&columns, &rows, idx, &conn, output, global.verbose);
    if !output.ci {
        if let Some(sid) = newest_halted(&conn) {
            let short: String = sid.chars().take(8).collect();
            output.line(&format!(
                "Resume interrupted session: agent session resume {short}"
            ));
            output.line("Or:                    agent session resume last");
        }
    }
    table_result
}

fn normalize_statuses(raw: &[String]) -> Result<Vec<String>, AgentError> {
    let mut out = Vec::new();
    for value in raw {
        let upper = value.to_uppercase();
        if !VALID_STATUSES.contains(&upper.as_str()) {
            return Err(AgentError::Config {
                message: format!(
                    "[status] must be one of {} (got '{value}')",
                    VALID_STATUSES.join(", ")
                ),
                field: Some("status".into()),
            });
        }
        if !out.contains(&upper) {
            out.push(upper);
        }
    }
    Ok(out)
}

fn value_ref_to_json(value: ValueRef<'_>) -> serde_json::Value {
    match value {
        ValueRef::Null => serde_json::Value::Null,
        ValueRef::Integer(i) => serde_json::Value::from(i),
        ValueRef::Real(f) => serde_json::Value::from(f),
        ValueRef::Text(t) => serde_json::Value::from(String::from_utf8_lossy(t).to_string()),
        ValueRef::Blob(b) => serde_json::Value::from(format!("<{} bytes>", b.len())),
    }
}

fn get_str(row: &[serde_json::Value], idx: Option<usize>) -> String {
    idx.and_then(|i| row.get(i))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string()
}

fn get_i64(row: &[serde_json::Value], idx: Option<usize>) -> i64 {
    idx.and_then(|i| row.get(i))
        .and_then(|v| v.as_i64())
        .unwrap_or(0)
}

fn print_table(
    _columns: &[String],
    rows: &[Vec<serde_json::Value>],
    idx: impl Fn(&str) -> Option<usize>,
    _conn: &Connection,
    output: &Output,
    verbose: bool,
) -> Result<(), AgentError> {
    output.line("SESSION   STATUS      PHASE     TOKENS  CREATED         TASK");
    output.line("--------  ----------  --------  ------  --------------  ------------------------------------------");
    for values in rows {
        let sid = get_str(values, idx("session_id"));
        let short_id = if verbose {
            sid.clone()
        } else {
            sid.chars().take(8).collect()
        };
        let status = get_str(values, idx("status"));
        let status_label = if status == "HALTED" {
            "HALTED \u{21ba}".to_string()
        } else {
            status.clone()
        };
        let phase = get_str(values, idx("phase"));
        let tokens = get_i64(values, idx("tokens_used"));
        let created_at = get_i64(values, idx("created_at"));
        let task: String = get_str(values, idx("task_description"))
            .chars()
            .take(50)
            .collect();
        let created = format_relative(created_at);
        let painted_status = output.paint(&status_label, status_color(&status));
        output.line(&format!(
            "{short_id:<8}  {painted_status:<10}  {phase:<8}  {tokens:>6}  {created:<14}  {task}"
        ));
    }
    Ok(())
}

fn status_color(status: &str) -> Color {
    match status {
        "COMPLETED" => Color::Green,
        "HALTED" => Color::Yellow,
        "FAILED" => Color::Red,
        "RUNNING" | "RESUMED" => Color::Blue,
        _ => Color::Cyan,
    }
}

fn format_relative(unix_seconds: i64) -> String {
    let created =
        DateTime::<Utc>::from_timestamp(unix_seconds, 0).unwrap_or(DateTime::<Utc>::UNIX_EPOCH);
    let now = Utc::now();
    let secs = (now - created).num_seconds().max(0);
    if secs < 60 {
        "just now".into()
    } else if secs < 3600 {
        format!("{} minutes ago", secs / 60)
    } else if secs < 86_400 {
        format!("{} hours ago", secs / 3600)
    } else if secs < 172_800 {
        "yesterday".into()
    } else {
        format!("{} days ago", secs / 86_400)
    }
}

fn newest_halted(conn: &Connection) -> Option<String> {
    conn.query_row(
        "SELECT session_id FROM sessions WHERE status = 'HALTED' \
         ORDER BY updated_at DESC, rowid DESC LIMIT 1",
        [],
        |row| row.get(0),
    )
    .ok()
}

/// Mark sessions left RUNNING by a killed process as HALTED
/// (sub-phase 3.8 orphan detection): stale = no update for 60s.
pub(super) fn detect_orphans(conn: &Connection, output: &Output) {
    let now = Utc::now().timestamp();
    let cutoff = now - 60;
    match conn.execute(
        "UPDATE sessions SET status = 'HALTED', interrupted_at = ?1, \
         interruption_reason = 'PROCESS_KILLED', updated_at = ?1 \
         WHERE status = 'RUNNING' AND updated_at < ?2",
        rusqlite::params![now, cutoff],
    ) {
        Ok(0) => {}
        Ok(n) => output.warn(&format!(
            "{n} interrupted session(s) detected and marked HALTED (see `agent session list`)"
        )),
        Err(_) => {}
    }
}
