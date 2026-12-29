//! Event loop: 100ms polling, key/mouse/resize events, and ticks.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use agent_core::types::AgentError;
use crossterm::event::{
    self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent,
    MouseEventKind,
};
use ratatui::backend::Backend;
use ratatui::layout::Rect;
use ratatui::Terminal;

use super::channels::{drain_channels, ControlMessage, TuiChannels};
use super::layout;
use super::render;
use super::render::log_panel;
use super::state::{AppState, PopupState};

pub const TICK_INTERVAL: Duration = Duration::from_millis(100);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyOutcome {
    Continue,
    Quit,
    Interrupted,
}

/// Main loop. Runs until the worker signals completion via
/// `worker_done`, or an I/O error. `q` / Ctrl+C set the shared
/// cancel flag (the worker checkpoints + halts) but do not exit
/// the loop early — rendering continues until the worker ends.
pub fn run_loop<B: Backend>(
    terminal: &mut Terminal<B>,
    state: &mut AppState,
    channels: &TuiChannels,
    worker_done: &AtomicBool,
) -> Result<(), AgentError> {
    let mut area = Rect::new(0, 0, 80, 24);
    let started = Instant::now();
    let base_elapsed = state.clock.elapsed_secs;
    let mut last_tick = Instant::now();

    loop {
        drain_channels(state, channels);
        terminal
            .draw(|frame| {
                area = frame.size();
                render::draw(frame, state);
            })
            .map_err(io_error)?;

        // Worker finished: one final drain + draw so the terminal
        // frame includes SessionComplete, then exit.
        if worker_done.load(Ordering::SeqCst) {
            drain_channels(state, channels);
            terminal
                .draw(|frame| {
                    render::draw(frame, state);
                })
                .map_err(io_error)?;
            return Ok(());
        }

        let timeout = TICK_INTERVAL.saturating_sub(last_tick.elapsed());
        let has_event = match event::poll(timeout) {
            Ok(has) => has,
            Err(err) => {
                if worker_done.load(Ordering::SeqCst) {
                    return Ok(());
                }
                return Err(io_error(err));
            }
        };
        if has_event {
            let event = event::read().map_err(io_error)?;
            log::trace!("TUI event: {:?}", event);
            match event {
                Event::Key(key) if is_actionable(key) => {
                    match handle_key_with_control(
                        state,
                        key,
                        visible_rows(area),
                        &channels.control_sender,
                    ) {
                        KeyOutcome::Continue => {}
                        KeyOutcome::Quit | KeyOutcome::Interrupted => {
                            crate::signals::cancel_flag().store(true, Ordering::SeqCst);
                        }
                    }
                }
                Event::Mouse(mouse) => handle_mouse(state, mouse, area),
                Event::Resize(_, _) => {}
                _ => {}
            }
        }

        if last_tick.elapsed() >= TICK_INTERVAL {
            let time_label = chrono::Local::now().format("%H:%M:%S").to_string();
            let elapsed = base_elapsed + started.elapsed().as_secs();
            state.tick(&time_label, elapsed);
            last_tick = Instant::now();
        }
    }
}

fn io_error(err: std::io::Error) -> AgentError {
    AgentError::Io {
        message: format!("terminal I/O error: {err}"),
        path: None,
    }
}

fn is_actionable(key: KeyEvent) -> bool {
    matches!(key.kind, KeyEventKind::Press | KeyEventKind::Repeat)
}

/// Rows visible inside the log panel border.
pub fn visible_rows(area: Rect) -> usize {
    area.height
        .saturating_sub(layout::TITLE_HEIGHT + layout::PHASE_HEIGHT)
        .saturating_sub(layout::STATUS_HEIGHT + layout::FOOTER_HEIGHT)
        .saturating_sub(2) as usize
}

pub fn handle_key_with_control(
    state: &mut AppState,
    key: KeyEvent,
    visible: usize,
    control: &std::sync::mpsc::Sender<ControlMessage>,
) -> KeyOutcome {
    // Any key closes the help popup. The key is not handled by the main view.
    if state.show_help {
        state.show_help = false;
        return KeyOutcome::Continue;
    }

    // An active popup consumes every key (sub-phase 3.9).
    if state.popup.is_some() {
        handle_popup_key(state, key, control);
        return KeyOutcome::Continue;
    }

    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
    let page = (visible / 2).max(1);
    match key.code {
        KeyCode::Char('c') if ctrl => KeyOutcome::Interrupted,
        KeyCode::Char('q') => KeyOutcome::Quit,
        KeyCode::Up | KeyCode::Char('k') => {
            state.scroll_up(1);
            KeyOutcome::Continue
        }
        KeyCode::Down | KeyCode::Char('j') => {
            state.scroll_down(1);
            KeyOutcome::Continue
        }
        KeyCode::PageUp => {
            state.scroll_up(page);
            KeyOutcome::Continue
        }
        KeyCode::PageDown => {
            state.scroll_down(page);
            KeyOutcome::Continue
        }
        KeyCode::Char('u') if ctrl => {
            state.scroll_up(page);
            KeyOutcome::Continue
        }
        KeyCode::Char('d') if ctrl => {
            state.scroll_down(page);
            KeyOutcome::Continue
        }
        KeyCode::Home | KeyCode::Char('g') => {
            state.jump_home();
            KeyOutcome::Continue
        }
        KeyCode::End | KeyCode::Char('G') => {
            state.jump_end();
            KeyOutcome::Continue
        }
        KeyCode::Char('v') => {
            state.toggle_verbose();
            KeyOutcome::Continue
        }
        KeyCode::Char('?') | KeyCode::Char('h') => {
            state.toggle_help();
            KeyOutcome::Continue
        }
        KeyCode::Tab => {
            state.cycle_focus();
            KeyOutcome::Continue
        }
        _ => KeyOutcome::Continue,
    }
}

/// Route one key while a popup is active. Tier-2 confirmations
/// take `y`/Enter (any other key denies); tier-3 takes typed
/// input (`allow` + Enter confirms, Esc denies); informational
/// popups dismiss on any key.
fn handle_popup_key(
    state: &mut AppState,
    key: KeyEvent,
    control: &std::sync::mpsc::Sender<ControlMessage>,
) {
    #[derive(PartialEq)]
    enum Action {
        Confirm,
        Deny,
        Dismiss,
        Type(char),
        Backspace,
        None,
    }
    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
    let action = match &state.popup {
        Some(PopupState::ConfirmCommand { tier: 3, .. }) => match key.code {
            KeyCode::Char('c') if ctrl => Action::Deny,
            KeyCode::Char(c) if !ctrl => Action::Type(c),
            KeyCode::Backspace => Action::Backspace,
            KeyCode::Enter => {
                if state.popup_input == "allow" {
                    Action::Confirm
                } else {
                    Action::Deny
                }
            }
            KeyCode::Esc => Action::Deny,
            _ => Action::None,
        },
        Some(PopupState::ConfirmCommand { .. }) => match key.code {
            KeyCode::Char('y') | KeyCode::Char('Y') | KeyCode::Enter => Action::Confirm,
            _ => Action::Deny,
        },
        Some(_) => Action::Dismiss,
        None => Action::None,
    };
    match action {
        Action::Confirm => {
            state.popup = None;
            state.popup_input.clear();
            let _ = control.send(ControlMessage::PopupConfirmed);
        }
        Action::Deny => {
            state.popup = None;
            state.popup_input.clear();
            let _ = control.send(ControlMessage::PopupDenied);
        }
        Action::Dismiss => {
            state.popup = None;
            state.popup_input.clear();
        }
        Action::Type(c) => state.popup_input.push(c),
        Action::Backspace => {
            state.popup_input.pop();
        }
        Action::None => {}
    }
}

pub fn handle_mouse(state: &mut AppState, mouse: MouseEvent, area: Rect) {
    if state.show_help || layout::is_too_small(area) {
        return;
    }
    let master = layout::master(area);
    let main = layout::main_content(master.main);
    let log = main.log;
    let inside_log = mouse.column >= log.x
        && mouse.column < log.right()
        && mouse.row >= log.y
        && mouse.row < log.bottom();
    if !inside_log {
        return;
    }

    match mouse.kind {
        MouseEventKind::ScrollUp => state.scroll_up(3),
        MouseEventKind::ScrollDown => state.scroll_down(3),
        MouseEventKind::Down(MouseButton::Left) => {
            if let Some(index) = clicked_entry(state, mouse.row, log) {
                state.selected_entry = Some(index);
            }
        }
        _ => {}
    }
}

fn clicked_entry(state: &AppState, row: u16, log: Rect) -> Option<usize> {
    let inner_top = log.y + 1;
    let inner_height = log.height.saturating_sub(2) as usize;
    if row < inner_top || row >= inner_top + inner_height as u16 {
        return None;
    }
    let total_lines = log_panel::build_lines(state).len();
    let start_line = total_lines.saturating_sub(inner_height + state.scroll_offset);
    let line_index = start_line + (row - inner_top) as usize;

    let mut current_line = 0usize;
    for (entry_index, entry) in state.entries.iter().enumerate() {
        if !entry.visible(state.verbose) {
            continue;
        }
        let expanded = state.verbose || state.selected_entry == Some(entry_index);
        let span = 1 + usize::from(expanded && entry.full_content.is_some());
        if line_index >= current_line && line_index < current_line + span {
            return Some(entry_index);
        }
        current_line += span;
    }
    None
}
