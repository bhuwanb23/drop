//! TUI skeleton: static placeholder state rendered with ratatui and crossterm.

mod channels;
mod events;
mod layout;
mod render;
mod state;
mod terminal;
mod theme;

#[cfg(test)]
mod tests;

use agent_core::types::AgentError;
use ratatui::backend::CrosstermBackend;
use ratatui::Terminal;

use crate::tui::channels::TuiChannels;
use crate::tui::state::AppState;
use crate::tui::terminal::TerminalGuard;

/// Start the TUI, run the event loop, and restore the terminal on exit.
pub fn run(task: &str) -> Result<(), AgentError> {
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

    // Step 3: initial state with static placeholder values and the real task.
    let mut state = AppState::placeholder(task);

    // Step 4: channels are created now; Phase 3 attaches the agent thread.
    let channels = TuiChannels::new();

    // Step 5: run the event loop. The guard restores the terminal below.
    let result = events::run_loop(&mut terminal, &mut state, &channels);

    // Defensive explicit restore; Drop also no-ops after this.
    guard.restore();
    result
}
