//! Rendering and input tests using ratatui's in-memory TestBackend.

use agent_core::trace::{LogEntry, LogTag, StateUpdate, TraceEvent, Tracer};
use agent_core::types::{BudgetState, CompletionVerdict, Phase, SessionId, SessionStatus};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::backend::TestBackend;
use ratatui::buffer::Buffer;
use ratatui::style::Color;
use ratatui::Terminal;

use std::sync::mpsc;

use super::events::{handle_key_with_control, handle_mouse, KeyOutcome};
use super::render;
use super::state::{AppState, PanelFocus, StepStatus, TierModels};

fn render_state(state: &AppState, width: u16, height: u16) -> Buffer {
    let backend = TestBackend::new(width, height);
    let mut terminal = Terminal::new(backend).expect("test terminal");
    terminal
        .draw(|frame| render::draw(frame, state))
        .expect("draw frame");
    terminal.backend().buffer().clone()
}

fn buffer_text(buffer: &Buffer) -> String {
    let mut text = String::new();
    for y in 0..buffer.area.height {
        for x in 0..buffer.area.width {
            text.push_str(buffer.get(x, y).symbol());
        }
        text.push('\n');
    }
    text
}

fn test_state() -> AppState {
    let mut state = AppState::new(
        "test task",
        Some("a3f8c2b1c2b1c2b1".to_string()),
        "agent/fix-auth-token".to_string(),
        TierModels {
            tier1: "qwen2.5-coder:7b".to_string(),
            tier2: "qwen2.5-coder:14b".to_string(),
            tier3: "qwen2.5-coder:32b".to_string(),
        },
        "nomic-embed-text:latest".to_string(),
        100_000,
        [5, 3, 15, 2],
        false,
    );
    for index in 0..20 {
        state.append_entry(LogEntry::new(LogTag::Info, format!("log line {index}")));
    }
    state
}

fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}

#[test]
fn placeholder_renders_all_regions_and_phase_bar() {
    let mut state = test_state();
    state.phase_slots[0].status = StepStatus::Completed;
    state.phase_slots[0].turns_used = Some(5);
    state.phase_slots[1].status = StepStatus::Completed;
    state.phase_slots[1].turns_used = Some(3);
    state.phase_slots[2].status = StepStatus::Active;
    state.phase_slots[2].turn_current = 7;
    state.current_phase = Phase::Execute;
    state.total_turns = 12;
    state.tokens_used = 18_500;
    state.clock.elapsed_secs = 222;
    state.pevg = 0.72;
    let buffer = render_state(&state, 120, 45);
    let text = buffer_text(&buffer);

    for expected in [
        "AGENT",
        "a3f8c2b1",
        "agent/fix-auth-token",
        "ORIENT",
        "PLAN",
        "EXECUTE",
        "VERIFY",
        "5 turns",
        "3 turns",
        "7/15",
        "pending",
        "Session Log",
        "Budget [NOMINAL]",
        "Task",
        "Performance",
        "Tier-2: qwen2.5-coder:14b",
        "active",
        "Turn: 12",
        "Tokens: 18,500",
        "Time: 03:42",
    ] {
        assert!(
            text.contains(expected),
            "missing {expected:?} in frame:\n{text}"
        );
    }
    // Newest placeholder log entry is at the bottom of the visible log.
    assert!(
        text.contains("PEVG: 0.72"),
        "newest log line missing:\n{text}"
    );
}

#[test]
fn budget_warning_changes_gauge_color_to_yellow() {
    let mut state = test_state();
    state.tokens_used = 24_000;
    state.budget_state = BudgetState::Warning;
    let buffer = render_state(&state, 100, 40);

    let mut yellow_bar_cells = 0;
    for y in 0..buffer.area.height {
        for x in 0..buffer.area.width {
            let cell = buffer.get(x, y);
            let filled_block = cell.symbol() == "█" && cell.fg == Color::Yellow;
            // Under the centered label the gauge swaps fg/bg to draw text.
            let label_background = cell.bg == Color::Yellow;
            if filled_block || label_background {
                yellow_bar_cells += 1;
            }
        }
    }
    assert!(
        yellow_bar_cells > 0,
        "expected yellow gauge cells for Warning state"
    );
    let text = buffer_text(&buffer);
    assert!(
        text.contains("Budget [WARNING]"),
        "warning title missing:\n{text}"
    );
}

#[test]
fn minimum_size_shows_degraded_message() {
    let state = test_state();
    let buffer = render_state(&state, 59, 20);
    let text = buffer_text(&buffer);
    assert!(
        text.contains("Terminal too small"),
        "degraded message missing:\n{text}"
    );
    assert!(text.contains("60×20"), "minimum size missing:\n{text}");
    assert!(text.contains("59×20"), "current size missing:\n{text}");
    assert!(
        !text.contains("Session Log"),
        "panels should not render below minimum"
    );
}

#[test]
fn help_popup_shows_title_and_keybindings() {
    let mut state = test_state();
    state.show_help = true;
    let buffer = render_state(&state, 100, 40);
    let text = buffer_text(&buffer);

    for expected in [
        "Help",
        "Navigation",
        "Scroll log up",
        "Toggle verbose mode",
        "Press any key to close",
    ] {
        assert!(
            text.contains(expected),
            "missing {expected:?} in popup:\n{text}"
        );
    }
}

#[test]
fn keys_scroll_toggle_and_quit() {
    let mut state = test_state();
    let (control_tx, _control_rx) = mpsc::channel();
    let visible = 16;

    assert_eq!(
        handle_key_with_control(&mut state, key(KeyCode::Down), visible, &control_tx),
        KeyOutcome::Continue
    );
    assert_eq!(state.scroll_offset, 0);
    assert_eq!(
        handle_key_with_control(&mut state, key(KeyCode::Up), visible, &control_tx),
        KeyOutcome::Continue
    );
    assert_eq!(state.scroll_offset, 1);
    assert!(!state.auto_follow);

    handle_key_with_control(&mut state, key(KeyCode::PageUp), visible, &control_tx);
    assert_eq!(state.scroll_offset, 1 + visible / 2);

    handle_key_with_control(&mut state, key(KeyCode::End), visible, &control_tx);
    assert_eq!(state.scroll_offset, 0);
    assert!(state.auto_follow);

    handle_key_with_control(&mut state, key(KeyCode::Home), visible, &control_tx);
    assert!(state.scroll_offset > 0);
    handle_key_with_control(&mut state, key(KeyCode::Char('G')), visible, &control_tx);
    assert_eq!(state.scroll_offset, 0);

    handle_key_with_control(&mut state, key(KeyCode::Tab), visible, &control_tx);
    assert_eq!(state.focus, PanelFocus::Info);
    handle_key_with_control(&mut state, key(KeyCode::Char('v')), visible, &control_tx);
    assert!(state.verbose);

    handle_key_with_control(&mut state, key(KeyCode::Char('?')), visible, &control_tx);
    assert!(state.show_help);
    let outcome =
        handle_key_with_control(&mut state, key(KeyCode::Char('q')), visible, &control_tx);
    assert_eq!(outcome, KeyOutcome::Continue, "any key closes popup only");
    assert!(!state.show_help);
    assert_eq!(state.focus, PanelFocus::Info, "closing key not applied");

    assert_eq!(
        handle_key_with_control(&mut state, key(KeyCode::Char('q')), visible, &control_tx),
        KeyOutcome::Quit
    );
    let ctrl_c = KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL);
    assert_eq!(
        handle_key_with_control(&mut state, ctrl_c, visible, &control_tx),
        KeyOutcome::Interrupted
    );
}

#[test]
fn mouse_scroll_in_log_panel_moves_log() {
    let mut state = test_state();
    let area = ratatui::layout::Rect::new(0, 0, 100, 40);
    let up = MouseEvent {
        kind: MouseEventKind::ScrollUp,
        column: 10,
        row: 15,
        modifiers: KeyModifiers::NONE,
    };
    handle_mouse(&mut state, up, area);
    assert_eq!(state.scroll_offset, 3);
    assert!(!state.auto_follow);

    let down = MouseEvent {
        kind: MouseEventKind::ScrollDown,
        column: 10,
        row: 15,
        modifiers: KeyModifiers::NONE,
    };
    handle_mouse(&mut state, down, area);
    assert_eq!(state.scroll_offset, 0);
    assert!(state.auto_follow);

    // Scroll outside the log panel (info panel) does nothing.
    let outside = MouseEvent {
        kind: MouseEventKind::ScrollUp,
        column: 90,
        row: 15,
        modifiers: KeyModifiers::NONE,
    };
    handle_mouse(&mut state, outside, area);
    assert_eq!(state.scroll_offset, 0);

    let click = MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: 10,
        row: 12,
        modifiers: KeyModifiers::NONE,
    };
    handle_mouse(&mut state, click, area);
    // Click selected some entry in the log panel.
    assert!(state.selected_entry.is_some());
}

#[test]
fn tick_advances_spinner_and_clock() {
    let mut state = test_state();
    let before = state.spinner_frame;
    state.tick("15:04:05", 10);
    assert_eq!(
        state.spinner_frame,
        (before + 1) % super::state::SPINNER_FRAMES.len()
    );
    assert_eq!(state.clock.time, "15:04:05");
    assert_eq!(state.clock.elapsed_secs, 10);
}

#[test]
fn scrolled_log_title_and_new_entries_indicator() {
    let mut state = test_state();
    state.scroll_up(4);
    state.append_entry(LogEntry::new(LogTag::Info, "new event while scrolled"));
    assert_eq!(state.new_entries, 1);

    let buffer = render_state(&state, 90, 30);
    let text = buffer_text(&buffer);
    assert!(
        text.contains("Session Log [scroll:"),
        "scroll title missing:\n{text}"
    );
    assert!(text.contains("↓ 1 new"), "new indicator missing:\n{text}");
}

#[test]
fn session_start_and_end_banners_flow_through_tracer_channels() {
    let channels = super::channels::TuiChannels::new();
    let tracer = Tracer::in_memory(
        SessionId::new(),
        Some(channels.log_sender.clone()),
        Some(channels.state_sender.clone()),
    )
    .expect("in-memory tracer");

    tracer
        .record(TraceEvent::SessionStarted {
            task_description: "test task".into(),
            git_branch: "main".into(),
            git_commit: "abc1234".into(),
            project_root: std::path::PathBuf::from("."),
            tier1_model: "unset".into(),
            tier2_model: "unset".into(),
            tier3_model: "unset".into(),
            token_budget: 35_000,
            complexity: None,
        })
        .unwrap();
    tracer
        .record(TraceEvent::SessionEnded {
            final_status: SessionStatus::Completed,
            verdict: CompletionVerdict::Complete,
            total_tokens: 0,
            total_turns: 0,
            wall_time_seconds: 0,
            nodes_completed: 0,
            nodes_total: 0,
        })
        .unwrap();

    let mut state = test_state();
    super::channels::drain_channels(&mut state, &channels);
    let messages: Vec<&str> = state.entries.iter().map(|e| e.message.as_str()).collect();
    assert!(
        messages.iter().any(|m| m.contains("Session started")),
        "missing session start banner"
    );
    assert!(
        messages.iter().any(|m| m.contains("Session ended")),
        "missing session end banner"
    );

    let buffer = render_state(&state, 120, 45);
    let text = buffer_text(&buffer);
    assert!(
        text.contains("Session ended"),
        "session end banner not rendered:\n{text}"
    );
    assert!(
        text.contains("COMPLETED"),
        "session end status missing:\n{text}"
    );
}

#[test]
fn log_panel_tag_colors_match_theme() {
    let cases = [
        (LogTag::Tool, Color::Cyan),
        (LogTag::Result, Color::Green),
        (LogTag::Fail, Color::Red),
        (LogTag::Sim, Color::Blue),
        (LogTag::Eil, Color::Yellow),
        (LogTag::Bard, Color::Magenta),
        (LogTag::Budget, Color::Rgb(255, 165, 0)),
        (LogTag::Phase, Color::White),
        (LogTag::Info, Color::White),
        (LogTag::Warn, Color::Yellow),
        (LogTag::Error, Color::Red),
    ];
    for (tag, expected) in cases {
        let mut state = test_state();
        state.entries.clear();
        state.entries.push(LogEntry::new(tag, "message"));
        let buffer = render_state(&state, 100, 24);
        let text = buffer_text(&buffer);
        let marker = format!("[{}]", tag.tag());
        let (row, line) = text
            .lines()
            .enumerate()
            .find(|(_, line)| line.contains(&marker))
            .expect("tag line rendered");
        let col = line.find(&marker).expect("tag column");
        let cell = buffer.get(col as u16, row as u16);
        assert_eq!(cell.fg, expected, "wrong color for {tag:?}");
    }
}

/// Sub-phase 3.6 T16 (channel half): an Entity state update from the
/// EXECUTE detector lands in current_entity/tdg_done/tdg_total.
#[test]
fn t16_entity_channel_updates_progress() {
    use super::channels::{drain_channels, TuiChannels};

    let channels = TuiChannels::new();
    let mut state = test_state();
    channels
        .state_sender
        .send(StateUpdate::Entity {
            name: "crate::module0::alpha".to_string(),
            done: 2,
            total: 5,
        })
        .expect("send entity update");
    let changed = drain_channels(&mut state, &channels);
    assert!(changed, "drain reports a change");
    assert_eq!(state.current_entity, "crate::module0::alpha");
    assert_eq!(state.tdg_done, 2);
    assert_eq!(state.tdg_total, 5);
}
