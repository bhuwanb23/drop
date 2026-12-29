//! TUI shell: ratatui rendering, crossterm input, and live trace channels.

pub(crate) mod channels;
mod events;
mod layout;
pub(crate) mod popup_policy;
mod render;
pub(crate) mod state;
pub(crate) mod state_types;
pub(crate) mod terminal;
mod theme;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_live;
#[cfg(test)]
mod tests_live2;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};

use agent_core::types::AgentError;
use ratatui::backend::{Backend, CrosstermBackend};
use ratatui::Terminal;

use crate::tui::channels::TuiChannels;
use crate::tui::state::AppState;
use crate::tui::terminal::TerminalGuard;

pub(crate) use crate::tui::terminal::emergency_restore as restore_terminal_for_signal;

/// Run the session worker on a spawned thread while the TUI
/// renders on this (main) thread (sub-phase 3.9). The worker
/// owns the loop and records `SessionEnded`; this function
/// restores the terminal, joins the worker, and returns its
/// result. `q` / Ctrl+C set the cancel flag; the loop keeps
/// rendering until the worker finishes.
pub fn run_live<T: Send + 'static>(
    state: AppState,
    channels: TuiChannels,
    worker: impl FnOnce() -> T + Send + 'static,
) -> Result<T, AgentError> {
    let mut guard = TerminalGuard::enter().map_err(|err| AgentError::Io {
        message: format!("could not initialize terminal: {err}"),
        path: None,
    })?;
    let backend = CrosstermBackend::new(std::io::stdout());
    let mut terminal = Terminal::new(backend).map_err(|err| AgentError::Io {
        message: format!("could not create terminal: {err}"),
        path: None,
    })?;
    terminal.clear().map_err(|err| AgentError::Io {
        message: format!("could not clear terminal: {err}"),
        path: None,
    })?;
    let out = run_live_with_terminal(&mut terminal, state, &channels, worker);
    guard.restore();
    out
}

/// Backend-generic core of [`run_live`] (tests drive it with a
/// `TestBackend` and a scripted worker).
pub fn run_live_with_terminal<T: Send + 'static, B: Backend>(
    terminal: &mut Terminal<B>,
    mut state: AppState,
    channels: &TuiChannels,
    worker: impl FnOnce() -> T + Send + 'static,
) -> Result<T, AgentError> {
    let (result_tx, result_rx) = mpsc::channel::<T>();
    let done = Arc::new(AtomicBool::new(false));
    let worker_done = Arc::clone(&done);
    let handle = std::thread::spawn(move || {
        let out = worker();
        let _ = result_tx.send(out);
        worker_done.store(true, Ordering::SeqCst);
    });
    let loop_result = events::run_loop(terminal, &mut state, channels, &done);
    if loop_result.is_err() {
        crate::signals::cancel_flag().store(true, Ordering::SeqCst);
    }
    let out = result_rx.recv().ok();
    let _ = handle.join();
    match (loop_result, out) {
        (Ok(()), Some(value)) => Ok(value),
        (Err(err), _) => Err(err),
        (Ok(()), None) => Err(AgentError::SessionFailed {
            message: "session worker terminated without a result".to_string(),
        }),
    }
}
