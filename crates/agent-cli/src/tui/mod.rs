//! TUI shell: ratatui rendering, crossterm input, and live trace channels.

pub(crate) mod channels;
mod events;
mod layout;
mod render;
mod state;
pub(crate) mod terminal;
mod theme;

#[cfg(test)]
mod tests;

use std::sync::Arc;
use std::time::Instant;

use agent_core::trace::{SessionInfo, TraceEvent, Tracer};
use agent_core::types::{AgentError, CompletionVerdict, SessionStatus};
use ratatui::backend::CrosstermBackend;
use ratatui::Terminal;

use crate::tui::channels::{drain_channels, TuiChannels};
use crate::tui::state::AppState;
use crate::tui::terminal::TerminalGuard;

pub(crate) use crate::tui::terminal::emergency_restore as restore_terminal_for_signal;

/// Start the TUI, run the event loop, record the session end, and restore the
/// terminal on exit.
pub fn run(
    task: &str,
    session: &SessionInfo,
    channels: TuiChannels,
    tracer: Arc<Tracer>,
) -> Result<(), AgentError> {
    // Step 1: terminal guard enables raw mode and alternate screen.
    let mut guard = TerminalGuard::enter().map_err(|err| AgentError::Io {
        message: format!("could not initialize terminal: {err}"),
        path: None,
    })?;

    // Step 2: create the ratatui terminal with the crossterm backend.
    let backend = CrosstermBackend::new(std::io::stdout());
    let mut terminal = Terminal::new(backend).map_err(|err| AgentError::Io {
        message: format!("could not create terminal: {err}"),
        path: None,
    })?;
    terminal.clear().map_err(|err| AgentError::Io {
        message: format!("could not clear terminal: {err}"),
        path: None,
    })?;

    // Step 3: initial state with placeholder values and real session metadata.
    let mut state = AppState::placeholder(task);
    let session_text = session.session_id.to_string();
    state.session_id = session_text.chars().take(8).collect();
    state.branch = session.git_branch.clone();
    state.tier_models.tier1 = session.tier1_model.clone();
    state.tier_models.tier2 = session.tier2_model.clone();
    state.tier_models.tier3 = session.tier3_model.clone();
    state.token_budget = session.token_budget as u64;

    // Step 4: run the event loop. The guard restores the terminal below.
    let started = Instant::now();
    let result = events::run_loop(&mut terminal, &mut state, &channels);

    // Step 5: record the real session end and flush the trace.
    let final_status = match &result {
        Ok(()) => SessionStatus::Completed,
        Err(AgentError::Interrupted { .. }) => SessionStatus::Halted,
        Err(_) => SessionStatus::Failed,
    };
    let end_event = TraceEvent::SessionEnded {
        final_status,
        verdict: CompletionVerdict::Complete,
        total_tokens: state.tokens_used as u32,
        total_turns: state.total_turns,
        wall_time_seconds: started.elapsed().as_secs(),
        nodes_completed: state.tdg_done,
        nodes_total: state.tdg_total,
    };
    if let Err(err) = tracer.record(end_event) {
        eprintln!("Warning: unable to write action trace — disk may be full. Session continues but trace may be incomplete. ({err})");
    }
    if let Err(err) = tracer.flush() {
        eprintln!("Warning: unable to flush action trace: {err}");
    }

    // Show the session end banner once before leaving the alternate screen.
    drain_channels(&mut state, &channels);
    let _ = terminal.draw(|frame| render::draw(frame, &state));

    // Defensive explicit restore; Drop also no-ops after this.
    guard.restore();
    result
}
