//! Sub-phase 3.9 live-data tests (guide T1–T15, adapted):
//! variant drains, log cap/order, auto-follow, gauge colors,
//! phase-bar buffer text, spinner wrap, TDG rows, fail flash,
//! popup routing, CI lines, performance widget, resume marker,
//! TestBackend run_live integration, degraded render.

#![allow(clippy::unwrap_used, clippy::panic, clippy::expect_used)]

use std::sync::mpsc;
use std::time::{Duration, Instant};

use agent_core::trace::{LogEntry, LogTag, StateUpdate, TraceEvent, Tracer};
use agent_core::types::{BudgetState, Phase, SessionId, SessionStatus};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::backend::TestBackend;
use ratatui::buffer::Buffer;
use ratatui::Terminal;

use super::channels::{drain_channels, TuiChannels};
use super::events::handle_key_with_control;
use super::render;
use super::state::{AppState, StepStatus, TierModels};

pub(crate) fn live_state(is_resumed: bool) -> AppState {
    AppState::new(
        "live task",
        Some("a3f8c2b1c2b1c2b1".to_string()),
        "agent/live".to_string(),
        TierModels {
            tier1: "tier-one-model".to_string(),
            tier2: "tier-two-model".to_string(),
            tier3: "tier-three-model".to_string(),
        },
        "nomic-embed-text:latest".to_string(),
        100_000,
        [5, 3, 15, 2],
        is_resumed,
    )
}

pub(crate) fn render_text(state: &AppState, width: u16, height: u16) -> String {
    let backend = TestBackend::new(width, height);
    let mut terminal = Terminal::new(backend).unwrap();
    terminal.draw(|frame| render::draw(frame, state)).unwrap();
    buffer_text(terminal.backend().buffer())
}

pub(crate) fn buffer_text(buffer: &Buffer) -> String {
    let mut text = String::new();
    for y in 0..buffer.area.height {
        for x in 0..buffer.area.width {
            text.push_str(buffer.get(x, y).symbol());
        }
        text.push('\n');
    }
    text
}

pub(crate) fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}

pub(crate) fn drain_one(state: &mut AppState, channels: &TuiChannels, update: StateUpdate) {
    channels.state_sender.send(update).unwrap();
    assert!(drain_channels(state, channels));
}

// T1: TurnStarted trace maps to Turns with the configured max.
#[test]
fn t1_turn_started_maps_to_turns_with_phase_max() {
    let channels = TuiChannels::new();
    let tracer = Tracer::in_memory(
        SessionId::new(),
        Some(channels.log_sender.clone()),
        Some(channels.state_sender.clone()),
    )
    .unwrap();
    tracer.set_phase_maxes([5, 3, 15, 2]);
    tracer.send_state(StateUpdate::PhaseChanged(Phase::Execute));
    tracer
        .record(TraceEvent::TurnStarted {
            phase: Phase::Execute,
            turn_number: 9,
            phase_turn: 2,
        })
        .unwrap();
    let mut state = live_state(false);
    drain_channels(&mut state, &channels);
    assert_eq!(state.turn_current, 2);
    assert_eq!(state.turn_max, 15);
    assert_eq!(state.total_turns, 9);
    assert_eq!(state.phase_slots[2].turn_current, 2);
    assert_eq!(state.phase_slots[2].turn_max, 15);
}

// T1: token fraction + model-call flags from state updates.
#[test]
fn t1_tokens_fraction_and_model_flags() {
    let channels = TuiChannels::new();
    let mut state = live_state(false);
    drain_one(
        &mut state,
        &channels,
        StateUpdate::TokensConsumed {
            used: 52_900,
            total: 100_000,
            state: BudgetState::Warning,
        },
    );
    assert_eq!(state.tokens_used, 52_900);
    assert_eq!(state.token_budget, 100_000);
    assert_eq!(state.budget_state, BudgetState::Warning);
    assert!((state.budget_ratio() - 0.529).abs() < 0.001);

    drain_one(
        &mut state,
        &channels,
        StateUpdate::ModelCallStarted {
            model_name: "qwen2.5-coder:32b".to_string(),
            phase: Phase::Execute,
        },
    );
    assert!(state.model_call_in_progress);
    assert_eq!(state.current_model, "qwen2.5-coder:32b");

    drain_one(
        &mut state,
        &channels,
        StateUpdate::ModelCallCompleted {
            prompt_tokens: 100,
            completion_tokens: 50,
            duration_ms: 250,
        },
    );
    assert!(!state.model_call_in_progress);
}

// T2: log order preserved, cap 1,000 drops oldest.
#[test]
fn t2_log_order_and_cap_1000() {
    let mut state = live_state(false);
    for index in 0..1105 {
        state.append_entry(LogEntry::new(LogTag::Info, format!("entry-{index}")));
    }
    assert_eq!(state.entries.len(), 1000);
    assert_eq!(state.entries[0].message, "entry-105");
    assert_eq!(state.entries[999].message, "entry-1104");
}

// T3: auto-follow off on scroll-up, ↓ N new badge, End restores.
#[test]
fn t3_auto_follow_and_new_entries_badge() {
    let (control_tx, _control_rx) = mpsc::channel();
    let mut state = live_state(false);
    for index in 0..30 {
        state.append_entry(LogEntry::new(LogTag::Info, format!("line {index}")));
    }
    handle_key_with_control(&mut state, key(KeyCode::Up), 10, &control_tx);
    assert!(!state.auto_follow);
    state.append_entry(LogEntry::new(LogTag::Info, "fresh"));
    state.append_entry(LogEntry::new(LogTag::Info, "fresher"));
    assert_eq!(state.new_entries, 2);
    let text = render_text(&state, 100, 40);
    assert!(text.contains("↓ 2 new"), "badge missing:\n{text}");

    handle_key_with_control(&mut state, key(KeyCode::End), 10, &control_tx);
    assert!(state.auto_follow);
    assert_eq!(state.new_entries, 0);
}

// T4: budget gauge colors differ per state (Warning yellow).
#[test]
fn t4_budget_color_per_state() {
    use ratatui::style::Color;
    assert_eq!(
        super::theme::budget_color(BudgetState::Warning),
        Color::Yellow
    );
    assert_eq!(
        super::theme::budget_color(BudgetState::Critical),
        Color::Red
    );
    assert_ne!(
        super::theme::budget_color(BudgetState::Nominal),
        super::theme::budget_color(BudgetState::Warning)
    );
    assert_ne!(
        super::theme::budget_color(BudgetState::Warning),
        super::theme::budget_color(BudgetState::Critical)
    );
}

// T5/T12: phase bar shows completed turns+duration, ↺ on resume,
// and ✗ for the interrupted phase of a halted session.
#[test]
fn t5_phase_bar_duration_resume_and_halted() {
    let channels = TuiChannels::new();
    let mut state = live_state(true);
    drain_one(
        &mut state,
        &channels,
        StateUpdate::PhaseChanged(Phase::Execute),
    );
    state.phase_slots[0].turns_used = Some(5);
    state.phase_slots[0].duration_secs = Some(222);
    drain_one(
        &mut state,
        &channels,
        StateUpdate::Turns {
            current: 4,
            max: 15,
            total: 9,
        },
    );
    let text = render_text(&state, 120, 45);
    assert!(text.contains("5 turns"), "completed turns missing:\n{text}");
    assert!(text.contains("03:42"), "duration missing:\n{text}");
    assert!(text.contains("↺4/15"), "resume marker missing:\n{text}");

    drain_one(
        &mut state,
        &channels,
        StateUpdate::SessionComplete {
            status: SessionStatus::Halted,
            nodes_completed: 1,
            nodes_total: 3,
        },
    );
    let text = render_text(&state, 120, 45);
    assert!(text.contains('✗'), "halted marker missing:\n{text}");
    assert_eq!(
        state.phase_slots[2].status,
        StepStatus::Active,
        "halted slot stays Active in state (render maps ✗)"
    );
}

// T6: spinner wraps at the frame count.
#[test]
fn t6_spinner_wraps() {
    let mut state = live_state(false);
    state.spinner_frame = super::state::SPINNER_FRAMES.len() - 1;
    state.tick("10:00:00", 1);
    assert_eq!(state.spinner_frame, 0);
}

// T7: TDG rows render completed/current/remaining.
#[test]
fn t7_tdg_rows_render() {
    let channels = TuiChannels::new();
    let mut state = live_state(false);
    drain_one(
        &mut state,
        &channels,
        StateUpdate::TdgProgress {
            completed_names: vec!["alpha".to_string()],
            current: Some("beta".to_string()),
            remaining_names: vec!["gamma".to_string()],
        },
    );
    assert_eq!(state.tdg_done, 1);
    assert_eq!(state.tdg_total, 3);
    assert_eq!(state.current_entity, "beta");
    let text = render_text(&state, 120, 45);
    assert!(
        text.contains("1/3 nodes complete"),
        "header missing:\n{text}"
    );
    assert!(text.contains("✓ alpha"), "completed row missing:\n{text}");
    assert!(text.contains("⟳ beta"), "current row missing:\n{text}");
    assert!(text.contains("← CURRENT"), "current tag missing:\n{text}");
    assert!(text.contains("→ gamma"), "remaining row missing:\n{text}");
}

// T8: failed tool flashes red briefly, then expires.
#[test]
fn t8_tool_fail_flash_and_expiry() {
    let channels = TuiChannels::new();
    let mut state = live_state(false);
    drain_one(
        &mut state,
        &channels,
        StateUpdate::ToolStarted("edit_file".to_string()),
    );
    assert_eq!(state.active_tool.as_deref(), Some("edit_file"));
    drain_one(
        &mut state,
        &channels,
        StateUpdate::ToolEnded {
            success: false,
            cache_hit: false,
        },
    );
    assert_eq!(state.active_tool, None);
    assert!(state.tool_fail_flash.is_some());
    let text = render_text(&state, 120, 45);
    assert!(text.contains("✗ failed"), "fail flash missing:\n{text}");

    state.tool_fail_flash = Some(Instant::now() - Duration::from_millis(400));
    let text = render_text(&state, 120, 45);
    assert!(!text.contains("✗ failed"), "flash should expire:\n{text}");
}
