//! Shared resume sequence (sub-phase 3.8) behind both
//! `agent session resume` and `agent run --resume`: resolves the
//! session, loads + verifies persisted state, shows the resume
//! banner, replays conversation history, and re-enters the PHA
//! loop. Fresh-run setup (health check, tiers, pull gate) is
//! mirrored leanly here; the session row already exists.

use std::collections::HashMap;
use std::str::FromStr;
use std::sync::atomic::AtomicU32;
use std::sync::Arc;

use agent_core::config::Config;
use agent_core::db;
use agent_core::trace::{TraceEvent, Tracer};
use agent_core::types::{AgentError, CompletionVerdict, Phase, SessionId, SessionStatus};
use chrono::{DateTime, Utc};
use rusqlite::Connection;
use session::ollama::llm::{LLMClient, TokenSinks};

use crate::cli::GlobalArgs;
use crate::output::Output;

use super::run::node_progress_names;
use super::session_list::detect_orphans;

pub struct ResumeRequest {
    /// Session id, unique prefix, or `last`.
    pub session_ref: String,
    pub force: bool,
    pub budget_override: Option<u32>,
    pub restart_phase: Option<Phase>,
    pub dry_run: bool,
    pub max_turns: Option<u8>,
    pub model_tier_override: Option<u8>,
}

fn validation(message: String) -> AgentError {
    AgentError::Validation {
        message,
        findings: Vec::new(),
    }
}

fn db_err(err: rusqlite::Error) -> AgentError {
    AgentError::Database {
        message: err.to_string(),
        query: None,
    }
}

fn resolve_session_id(conn: &Connection, reference: &str) -> Result<SessionId, AgentError> {
    if reference == "last" {
        let found: Option<String> = conn
            .query_row(
                "SELECT session_id FROM sessions WHERE status = 'HALTED' \
                 ORDER BY updated_at DESC, rowid DESC LIMIT 1",
                [],
                |row| row.get(0),
            )
            .ok();
        return found
            .and_then(|s| SessionId::from_str(&s).ok())
            .ok_or_else(|| validation("no HALTED session to resume".to_string()));
    }
    if let Ok(exact) = SessionId::from_str(reference) {
        let exists: bool = conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM sessions WHERE session_id = ?1)",
                rusqlite::params![exact.to_string()],
                |row| row.get(0),
            )
            .unwrap_or(false);
        if exists {
            return Ok(exact);
        }
    }
    let mut stmt = conn
        .prepare(
            "SELECT session_id FROM sessions WHERE session_id LIKE ?1 || '%' \
             ORDER BY updated_at DESC",
        )
        .map_err(db_err)?;
    let matches: Vec<String> = stmt
        .query_map(rusqlite::params![reference], |row| row.get(0))
        .map_err(db_err)?
        .filter_map(Result::ok)
        .collect();
    match matches.len() {
        1 => SessionId::from_str(&matches[0])
            .map_err(|e| validation(format!("invalid session id '{}': {e}", matches[0]))),
        0 => Err(validation(format!(
            "no session matches '{reference}'; see `agent session list`"
        ))),
        n => Err(validation(format!(
            "session prefix '{reference}' is ambiguous ({n} matches); use more characters"
        ))),
    }
}

fn config_budget_for(config: &Config, complexity: Option<&str>) -> u32 {
    match complexity {
        Some("Complex") => config.budget.complex_task_tokens,
        Some("Moderate") => config.budget.moderate_task_tokens,
        _ => config.budget.simple_task_tokens,
    }
}

fn ago_text(unix_seconds: i64) -> String {
    let created =
        DateTime::<Utc>::from_timestamp(unix_seconds, 0).unwrap_or(DateTime::<Utc>::UNIX_EPOCH);
    let secs = (Utc::now() - created).num_seconds().max(0);
    if secs < 60 {
        "just now".to_string()
    } else if secs < 3600 {
        format!("{} minutes ago", secs / 60)
    } else if secs < 86_400 {
        format!("{} hours ago", secs / 3600)
    } else {
        format!("{} days ago", secs / 86_400)
    }
}

/// Execute a resume (`agent session resume` / `agent run --resume`).
pub fn execute(
    request: ResumeRequest,
    global: &GlobalArgs,
    config: &Config,
) -> Result<(), AgentError> {
    let output = Output::from_global(global);
    let root = global.resolved_project_root.clone();
    output.debug(&format!(
        "resume ref={} force={} budget_override={:?} restart_phase={:?} tier_override={:?}",
        request.session_ref,
        request.force,
        request.budget_override,
        request.restart_phase,
        request.model_tier_override
    ));

    let (conn, _path) = db::open_project(&root).map_err(|e| AgentError::Database {
        message: e.to_string(),
        query: None,
    })?;
    detect_orphans(&conn, &output);
    let session_id = resolve_session_id(&conn, &request.session_ref)?;
    let complexity: Option<String> = conn
        .query_row(
            "SELECT complexity FROM sessions WHERE session_id = ?1",
            rusqlite::params![session_id.to_string()],
            |row| row.get(0),
        )
        .ok();

    let (ollama_state, tier_assignment) = super::resume_setup::setup_assignment(config, &output)?;
    let channels = if global.ci {
        None
    } else {
        Some(crate::tui::channels::TuiChannels::new())
    };
    let (trace_conn, _trace_path) = db::open_project(&root).map_err(|e| AgentError::Database {
        message: e.to_string(),
        query: None,
    })?;
    let tracer = Arc::new(Tracer::new(
        trace_conn,
        session_id,
        channels.as_ref().map(|c| c.log_sender.clone()),
        channels.as_ref().map(|c| c.state_sender.clone()),
        Arc::new(AtomicU32::new(1)),
    ));

    let opts = session::pha::resume::ResumeOptions {
        budget_override: request.budget_override,
        config_budget: config_budget_for(config, complexity.as_deref()),
        restart_phase: request.restart_phase,
    };
    let mut resumed = session::pha::resume::load_resume_state(
        &conn,
        &session_id,
        &config.phases,
        &tier_assignment,
        Arc::clone(&tracer),
        &opts,
    )?;
    if let Some(max_turns) = request.max_turns {
        resumed.state.phase_limits.execute_max = max_turns;
    }
    if resumed.resume_count_before >= 5 {
        output.warn(&format!(
            "this session has already been resumed {} times; continuing anyway",
            resumed.resume_count_before
        ));
    }

    // Resume banner.
    let phase = resumed.state.current_phase;
    let reason = resumed.interruption_reason.as_deref().unwrap_or("UNKNOWN");
    let when = resumed
        .interrupted_at
        .map_or_else(|| "unknown time".to_string(), ago_text);
    output.line(&format!("Resuming session {session_id}"));
    output.line(&format!("Task: {}", resumed.state.task_description()));
    output.line(&format!("Interrupted {when} ({reason})"));
    let next_turn = resumed
        .state
        .turn_counters
        .turns_for(phase)
        .saturating_add(1);
    output.line(&format!("Resume point: {phase:?} turn {next_turn}"));
    let (done_names, remaining_names) = node_progress_names(&resumed.state);
    if !done_names.is_empty() || !remaining_names.is_empty() {
        output.line(&format!(
            "Progress: ✓ {} done ({}), → {} remaining ({})",
            done_names.len(),
            done_names.join(", "),
            remaining_names.len(),
            remaining_names.join(", ")
        ));
    }
    let budget_pct = if resumed.budget.task_budget > 0 {
        resumed.budget.tokens_used * 100 / resumed.budget.task_budget
    } else {
        0
    };
    output.line(&format!(
        "Budget: {}/{} tokens used ({budget_pct}%)",
        resumed.budget.tokens_used, resumed.budget.task_budget
    ));

    // Consistency verification.
    let report = session::pha::resume_check::verify_consistency(
        &conn,
        &session_id,
        &mut resumed.state,
        &resumed.budget,
        resumed.budget_was_raised,
        &root,
        resumed.git_branch.as_deref(),
        resumed.git_commit.as_deref(),
    );
    if let Some(note) = &report.git_note {
        output.line(&format!("Git: {note}"));
    }
    for warning in &report.warnings {
        output.warn(warning);
    }
    if let Some(note) = &report.budget_note {
        output.line(&format!("Budget check: {note}"));
    }
    if report.block_resume {
        let message = report
            .git_note
            .clone()
            .or_else(|| report.budget_note.clone())
            .unwrap_or_else(|| "resume blocked by consistency checks".to_string());
        return Err(validation(message));
    }
    if report.user_confirmation_required && !request.force {
        if global.ci {
            return Err(validation(
                "files changed since the session started and confirmation is \
                 required before resuming; rerun with --force to proceed"
                    .to_string(),
            ));
        }
        let answer = output.read_line("Resume anyway despite changed files? [y/N]:")?;
        let answer = answer.trim().to_ascii_lowercase();
        if answer != "y" && answer != "yes" {
            return Err(validation("resume aborted by user".to_string()));
        }
    }

    if request.dry_run {
        output.line("Dry run: session would resume from the checkpoint above.");
        return Ok(());
    }
    session::pha::resume::mark_resumed(&conn, &session_id);
    let budget = Arc::new(std::sync::Mutex::new(resumed.budget));
    let llm_client = Arc::new(LLMClient::new(
        &ollama_state,
        &tier_assignment,
        config,
        Arc::clone(&budget),
        Arc::clone(&tracer),
        TokenSinks::default(),
    ));
    let tool_context = tools::ToolContext {
        session_id,
        project_root: root.clone(),
        tracer: Arc::clone(&tracer),
        turn: Arc::new(AtomicU32::new(1)),
    };
    let dispatcher = super::resume_setup::build_tool_dispatcher(&root, session_id, config, &tracer);
    // Replay conversation history for the resume phase and seed.
    let max_tokens = usize::try_from(resumed.state.context_tokens_for_phase(phase))
        .unwrap_or(0)
        .max(1024);
    let mut messages =
        session::pha::history_replay::replay_phase_messages(&conn, &session_id, phase, max_tokens);
    messages.push(session::pha::history_replay::reentry_message(
        &resumed.state,
    ));
    let seed: HashMap<Phase, Vec<session::ollama::llm::ChatMessage>> =
        HashMap::from([(phase, messages)]);

    let loop_started = std::time::Instant::now();
    let (loop_conn, _loop_path) = db::open_project(&root).map_err(|e| AgentError::Database {
        message: e.to_string(),
        query: None,
    })?;
    let loop_result = session::pha::run_session_resumed_blocking(
        &mut resumed.state,
        &loop_conn,
        &llm_client,
        &dispatcher,
        &tool_context,
        &budget,
        &session::pha::SessionLoopParams {
            max_rounds: config.phases.max_tool_calls_per_turn,
            max_content_chars: usize::try_from(config.knowledge.tool_results_slot_tokens * 3)
                .unwrap_or(usize::MAX),
            plan_max_corrections: config.phases.plan_max_correction_attempts,
            dfpep_config: knowledge::dfpep::DFPEPConfig::from_knowledge(&config.knowledge),
            checkpoint_interval_turns: config.phases.checkpoint_interval_turns,
            cancel: crate::signals::cancel_flag(),
        },
        seed,
    );
    let loop_wall_secs = loop_started.elapsed().as_secs();
    let loop_total_turns = resumed.state.turn_counters.total();
    let loop_total_tokens = match budget.lock() {
        Ok(tracker) => tracker.tokens_used,
        Err(poisoned) => poisoned.into_inner().tokens_used,
    };

    let (final_status, verdict) = match loop_result {
        session::pha::LoopResult::TaskComplete => {
            (SessionStatus::Completed, CompletionVerdict::Complete)
        }
        session::pha::LoopResult::PartialComplete => {
            (SessionStatus::Completed, CompletionVerdict::PartialComplete)
        }
        session::pha::LoopResult::Failed => (SessionStatus::Failed, CompletionVerdict::Blocked),
        session::pha::LoopResult::Halted | session::pha::LoopResult::BudgetExhausted => {
            (SessionStatus::Halted, CompletionVerdict::PartialComplete)
        }
        session::pha::LoopResult::Interrupted => {
            (SessionStatus::Halted, CompletionVerdict::Blocked)
        }
    };
    let nodes_total = resumed
        .state
        .plan_state
        .task_plan_full
        .as_ref()
        .map_or(0, |plan| plan.topological_order.len());
    let end_event = TraceEvent::SessionEnded {
        final_status,
        verdict,
        total_tokens: loop_total_tokens,
        total_turns: loop_total_turns,
        wall_time_seconds: loop_wall_secs,
        nodes_completed: u32::try_from(resumed.state.execute_state.completed_count())
            .unwrap_or(u32::MAX),
        nodes_total: u32::try_from(nodes_total).unwrap_or(u32::MAX),
    };
    if let Err(err) = tracer.record(end_event) {
        output.warn(&format!("unable to write session-end trace: {err}"));
    }
    if let Err(err) = tracer.flush() {
        output.warn(&format!("unable to flush action trace: {err}"));
    }

    match loop_result {
        session::pha::LoopResult::TaskComplete | session::pha::LoopResult::PartialComplete => {
            output.line("Task Complete (resumed session)");
            output.line(&format!(
                "Session: {loop_total_turns} turns, {loop_total_tokens} tokens, {loop_wall_secs}s"
            ));
            Ok(())
        }
        session::pha::LoopResult::Interrupted => {
            let (done, remaining) = node_progress_names(&resumed.state);
            output.line("Session interrupted. Progress saved.");
            output.line(&format!(
                "Completed: {}/{} nodes ({})",
                done.len(),
                done.len() + remaining.len(),
                done.join(", ")
            ));
            output.line(&format!("Remaining: {}", remaining.join(", ")));
            Err(AgentError::Interrupted {
                checkpoint_exists: true,
            })
        }
        session::pha::LoopResult::BudgetExhausted => {
            output.line("Budget exhausted. Progress saved — resume with a larger budget.");
            Err(AgentError::Halted {
                message: format!(
                    "session halted after {loop_total_turns} turns ({loop_total_tokens} tokens)"
                ),
            })
        }
        session::pha::LoopResult::Halted => Err(AgentError::Halted {
            message: format!(
                "session halted after {loop_total_turns} turns ({loop_total_tokens} tokens)"
            ),
        }),
        session::pha::LoopResult::Failed => Err(AgentError::SessionFailed {
            message: "session loop failed".to_string(),
        }),
    }
}
