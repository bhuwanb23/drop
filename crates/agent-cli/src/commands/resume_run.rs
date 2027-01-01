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
use agent_core::trace::Tracer;
use agent_core::types::{AgentError, Phase, SessionId};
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

    // Sub-phase 3.9: CI state sink (see run.rs).
    if global.ci {
        crate::output::install_ci_state_sink(&tracer);
    }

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
    // Sub-phase 3.9: publish phase maxima (honoring the --max-turns
    // override above) + active models for the live TUI / CI sink.
    tracer.set_phase_maxes([
        u32::from(config.phases.orient_max_turns),
        u32::from(config.phases.plan_max_turns),
        u32::from(resumed.state.phase_limits.execute_max),
        u32::from(config.phases.verify_max_turns),
    ]);
    tracer.send_state(agent_core::trace::StateUpdate::ActiveModelChanged {
        tier1: tier_assignment.tier1_model.clone(),
        tier2: tier_assignment.tier2_model.clone(),
        tier3: tier_assignment.tier3_model.clone(),
        embedding: tier_assignment.embedding_model.label(),
    });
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
    // Sub-phase 3.9: seed the live TUI state from the checkpoint
    // before the state moves into the worker thread.
    let mut tui_init_state = crate::tui::state::AppState::new(
        resumed.state.task_description().to_string(),
        Some(session_id.to_string()),
        resumed.git_branch.clone().unwrap_or_default(),
        crate::tui::state::TierModels {
            tier1: tier_assignment.tier1_model.clone(),
            tier2: tier_assignment.tier2_model.clone(),
            tier3: tier_assignment.tier3_model.clone(),
        },
        tier_assignment.embedding_model.label(),
        u64::from(resumed.budget.task_budget),
        [
            config.phases.orient_max_turns,
            config.phases.plan_max_turns,
            resumed.state.phase_limits.execute_max,
            config.phases.verify_max_turns,
        ],
        true,
    );
    tui_init_state.seed_from_resumed(&resumed.state, &resumed.budget);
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
    let tui_policy: Option<Arc<dyn session::toolcall::ConfirmationPolicy>> =
        channels.as_ref().map(|channels| {
            let policy: Arc<dyn session::toolcall::ConfirmationPolicy> =
                Arc::new(crate::tui::popup_policy::TuiConfirmationPolicy::new(
                    Arc::clone(&tracer),
                    Arc::clone(&channels.control_receiver),
                    crate::signals::cancel_flag(),
                ));
            policy
        });
    // 4.7: one pre-flight gate shared by the edit tools and the loop.
    let preflight_gate = session::pha::sim::PreflightGate::from_phases(&config.phases);
    let dispatcher = super::resume_setup::build_tool_dispatcher(
        &root,
        session_id,
        config,
        &tracer,
        tui_policy,
        &preflight_gate,
    );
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

    // Sub-phase 3.9: consistency warnings also surface as a TUI
    // popup in interactive mode (the warn lines above cover CI).
    if channels.is_some() && !report.warnings.is_empty() {
        tracer.send_state(agent_core::trace::StateUpdate::PopupRequest {
            kind: agent_core::trace::PopupKind::ConsistencyWarning {
                warnings: report.warnings.clone(),
            },
        });
    }
    let loop_started = std::time::Instant::now();
    let resumed_state = Arc::new(std::sync::Mutex::new(resumed.state));
    let loop_params = session::pha::SessionLoopParams {
        max_rounds: config.phases.max_tool_calls_per_turn,
        max_content_chars: usize::try_from(config.knowledge.tool_results_slot_tokens * 3)
            .unwrap_or(usize::MAX),
        plan_max_corrections: config.phases.plan_max_correction_attempts,
        dfpep_config: knowledge::dfpep::DFPEPConfig::from_knowledge(&config.knowledge),
        checkpoint_interval_turns: config.phases.checkpoint_interval_turns,
        budget_config: config.budget.clone(),
        sim_runner: Arc::new(session::pha::sim::SIMRunner::with_stubs(
            Arc::clone(&tracer),
            config.phases.sim_budget_ms,
            config.phases.checkpoint_interval_turns,
            session::pha::sim::pevg::PevgConfig::from_phases(&config.phases),
            session::pha::sim::TeccsConfig::from_phases(&config.phases),
            session::pha::sim::RetryPolicy::from_phases(&config.phases),
            session::pha::sim::PlanAnchorConfig::from_phases(&config.phases),
            session::pha::sim::MlldConfig::from_phases(&config.phases),
            session::pha::sim::PreflightConfig::from_phases(&config.phases),
        )),
        // 4.6: resume builds no EmbeddingClient (lexical path).
        embedding_provider: None,
        preflight_gate: Arc::clone(&preflight_gate),
        cancel: crate::signals::cancel_flag(),
    };
    // Sub-phase 3.9: interactive resume runs the loop on a worker
    // thread under the live TUI (worker records SessionEnded);
    // CI runs inline and records SessionEnded here.
    let loop_result = if let Some(channels) = channels {
        let worker_state = Arc::clone(&resumed_state);
        let worker_budget = Arc::clone(&budget);
        let worker_llm = Arc::clone(&llm_client);
        let worker_tracer = Arc::clone(&tracer);
        let worker_root = root.clone();
        let worker_started = loop_started;
        crate::tui::run_live(tui_init_state, channels, move || {
            let (loop_conn, _loop_path) = match db::open_project(&worker_root) {
                Ok(pair) => pair,
                Err(err) => {
                    log::warn!("live resume worker: could not open project DB: {err}");
                    return session::pha::LoopResult::Failed;
                }
            };
            let result = {
                let mut guard = worker_state.lock().unwrap_or_else(|p| p.into_inner());
                let r = session::pha::run_session_resumed_blocking(
                    &mut guard,
                    &loop_conn,
                    &worker_llm,
                    &dispatcher,
                    &tool_context,
                    &worker_budget,
                    &loop_params,
                    seed,
                );
                super::run::record_session_ended(
                    &worker_tracer,
                    &guard,
                    &worker_budget,
                    r,
                    worker_started.elapsed().as_secs(),
                );
                r
            };
            result
        })?
    } else {
        let (loop_conn, _loop_path) =
            db::open_project(&root).map_err(|e| AgentError::Database {
                message: e.to_string(),
                query: None,
            })?;
        let result = {
            let mut guard = resumed_state.lock().unwrap_or_else(|p| p.into_inner());
            let r = session::pha::run_session_resumed_blocking(
                &mut guard,
                &loop_conn,
                &llm_client,
                &dispatcher,
                &tool_context,
                &budget,
                &loop_params,
                seed,
            );
            super::run::record_session_ended(
                &tracer,
                &guard,
                &budget,
                r,
                loop_started.elapsed().as_secs(),
            );
            r
        };
        result
    };
    let loop_wall_secs = loop_started.elapsed().as_secs();
    let resumed_guard = resumed_state.lock().unwrap_or_else(|p| p.into_inner());
    let loop_total_turns = resumed_guard.turn_counters.total();
    let loop_total_tokens = match budget.lock() {
        Ok(tracker) => tracker.tokens_used,
        Err(poisoned) => poisoned.into_inner().tokens_used,
    };

    match loop_result {
        session::pha::LoopResult::TaskComplete | session::pha::LoopResult::PartialComplete => {
            output.line("Task Complete (resumed session)");
            output.line(&format!(
                "Session: {loop_total_turns} turns, {loop_total_tokens} tokens, {loop_wall_secs}s"
            ));
            Ok(())
        }
        session::pha::LoopResult::Interrupted => {
            let (done, remaining) = node_progress_names(&resumed_guard);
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
