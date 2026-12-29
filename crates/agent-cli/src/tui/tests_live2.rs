//! Sub-phase 3.9 live-data tests, part 2 (guide T9–T15):
//! popup routing, CI lines, performance widget, popup install,
//! TestBackend run_live integration, degraded render.

#![allow(clippy::unwrap_used, clippy::panic, clippy::expect_used)]

use std::sync::{mpsc, Arc};

use agent_core::trace::{LogEntry, LogTag, PopupKind, StateUpdate, TraceEvent, Tracer};
use agent_core::types::{BudgetState, CompletionVerdict, Phase, SessionId, SessionStatus};
use crossterm::event::KeyCode;
use ratatui::backend::TestBackend;
use ratatui::Terminal;

use super::channels::{ControlMessage, TuiChannels};
use super::events::handle_key_with_control;
use super::state::PopupState;
use super::tests_live::{buffer_text, drain_one, key, live_state, render_text};
use crate::output::ci_state_line;

// T9: popup key routing (tier-2 y/n, tier-3 typed allow, dismiss).
#[test]
fn t9_popup_key_routing() {
    let (control_tx, control_rx) = mpsc::channel();
    let mut state = live_state(false);

    state.popup = Some(PopupState::ConfirmCommand {
        command: "run_command ls".to_string(),
        tier: 2,
    });
    handle_key_with_control(&mut state, key(KeyCode::Char('y')), 10, &control_tx);
    assert!(state.popup.is_none());
    assert_eq!(
        control_rx.try_recv().unwrap(),
        ControlMessage::PopupConfirmed
    );

    state.popup = Some(PopupState::ConfirmCommand {
        command: "run_command rm -rf build".to_string(),
        tier: 3,
    });
    for c in "allowx".chars() {
        handle_key_with_control(&mut state, key(KeyCode::Char(c)), 10, &control_tx);
    }
    handle_key_with_control(&mut state, key(KeyCode::Backspace), 10, &control_tx);
    assert_eq!(state.popup_input, "allow");
    handle_key_with_control(&mut state, key(KeyCode::Enter), 10, &control_tx);
    assert!(state.popup.is_none());
    assert_eq!(
        control_rx.try_recv().unwrap(),
        ControlMessage::PopupConfirmed
    );

    state.popup = Some(PopupState::ConfirmCommand {
        command: "git_commit wip".to_string(),
        tier: 2,
    });
    handle_key_with_control(&mut state, key(KeyCode::Esc), 10, &control_tx);
    assert_eq!(control_rx.try_recv().unwrap(), ControlMessage::PopupDenied);
    assert!(matches!(
        control_rx.try_recv(),
        Err(mpsc::TryRecvError::Empty)
    ));

    state.popup = Some(PopupState::ImpossibilityDeclared {
        summary: "needs a GPU".to_string(),
    });
    handle_key_with_control(&mut state, key(KeyCode::Char('q')), 10, &control_tx);
    assert!(
        state.popup.is_none(),
        "informational popup dismisses on any key"
    );
}

// T10/T14: exact CI line formats.
#[test]
fn t14_ci_state_line_exact_formats() {
    assert_eq!(
        ci_state_line(&StateUpdate::PhaseChanged(Phase::Plan)).as_deref(),
        Some("agent: phase → PLAN")
    );
    assert_eq!(
        ci_state_line(&StateUpdate::Turns {
            current: 2,
            max: 15,
            total: 9,
        })
        .as_deref(),
        Some("agent: turn 2/15 (total: 9)")
    );
    assert_eq!(
        ci_state_line(&StateUpdate::TokensConsumed {
            used: 52_900,
            total: 100_000,
            state: BudgetState::Warning,
        })
        .as_deref(),
        Some("agent: tokens 52900/100000 (52.9%) WARNING")
    );
    assert_eq!(
        ci_state_line(&StateUpdate::ToolStarted("edit_file".to_string())).as_deref(),
        Some("agent: tool → edit_file")
    );
    assert_eq!(
        ci_state_line(&StateUpdate::Entity {
            name: "validate".to_string(),
            done: 1,
            total: 3,
        })
        .as_deref(),
        Some("agent: node complete — validate (1/3)")
    );
    assert_eq!(
        ci_state_line(&StateUpdate::TdgProgress {
            completed_names: vec!["alpha".to_string(), "beta".to_string()],
            current: None,
            remaining_names: vec![],
        })
        .as_deref(),
        Some("agent: node complete — beta")
    );
    assert_eq!(
        ci_state_line(&StateUpdate::SessionComplete {
            status: SessionStatus::Completed,
            nodes_completed: 3,
            nodes_total: 5,
        })
        .as_deref(),
        Some("agent: session COMPLETED (3/5 nodes)")
    );
    assert_eq!(
        ci_state_line(&StateUpdate::ModelCallStarted {
            model_name: "m".to_string(),
            phase: Phase::Plan,
        }),
        None
    );
}

// T11: performance widget active tier, embedding line, estimates.
#[test]
fn t11_performance_widget_live_fields() {
    let mut state = live_state(false);
    state.current_phase = Phase::Execute;
    state.tokens_per_turn_history.extend([1000, 2000]);
    state.estimated_remaining_turns = 7;
    state.embedding_coverage = Some((25, 100));
    let text = render_text(&state, 120, 45);
    assert!(
        text.contains("Tier-3: tier-three-model"),
        "tier3 row missing:\n{text}"
    );
    assert!(text.contains("← active"), "active marker missing:\n{text}");
    assert!(
        text.contains("Semantic: ⟳ 25/100 (25%)"),
        "embedding progress missing:\n{text}"
    );
    assert!(
        text.contains("Tokens/turn: 1,500 avg"),
        "tokens/turn missing:\n{text}"
    );
    assert!(text.contains("~7"), "estimate missing:\n{text}");

    let mut state = live_state(false);
    state.current_phase = Phase::Plan;
    let text = render_text(&state, 120, 45);
    assert!(
        text.contains("Est. turns remaining: —"),
        "pre-execute estimate missing:\n{text}"
    );
    assert!(
        text.contains("✓ current"),
        "embedding current missing:\n{text}"
    );
}

// T10: PopupRequest state update installs the popup (tier kept).
#[test]
fn t10_popup_request_installs_popup() {
    let channels = TuiChannels::new();
    let mut state = live_state(false);
    drain_one(
        &mut state,
        &channels,
        StateUpdate::PopupRequest {
            kind: PopupKind::ConfirmCommand {
                command: "run_command ls".to_string(),
                tier: 3,
            },
        },
    );
    assert_eq!(
        state.popup,
        Some(PopupState::ConfirmCommand {
            command: "run_command ls".to_string(),
            tier: 3,
        })
    );
    let text = render_text(&state, 120, 45);
    assert!(
        text.contains("Destructive action"),
        "tier-3 popup missing:\n{text}"
    );
}

// T13 (adapted): scripted real-tracer worker under TestBackend
// run_live_with_terminal renders the full live frame.
#[test]
fn t13_run_live_with_scripted_worker() {
    let channels = TuiChannels::new();
    let tracer = Arc::new(
        Tracer::in_memory(
            SessionId::new(),
            Some(channels.log_sender.clone()),
            Some(channels.state_sender.clone()),
        )
        .unwrap(),
    );
    let worker_tracer = Arc::clone(&tracer);
    let worker_log = channels.log_sender.clone();
    let worker = move || {
        worker_tracer.send_state(StateUpdate::PhaseChanged(Phase::Plan));
        worker_tracer.send_state(StateUpdate::PhaseChanged(Phase::Execute));
        worker_tracer.send_state(StateUpdate::Turns {
            current: 4,
            max: 15,
            total: 9,
        });
        worker_tracer.send_state(StateUpdate::TokensConsumed {
            used: 52_900,
            total: 100_000,
            state: BudgetState::Nominal,
        });
        worker_tracer.send_state(StateUpdate::TdgProgress {
            completed_names: vec!["alpha".to_string()],
            current: Some("beta".to_string()),
            remaining_names: vec![],
        });
        let _ = worker_log.send(LogEntry::new(LogTag::Tool, "edit_file src/main.rs"));
        let _ = worker_tracer.record(TraceEvent::SessionEnded {
            final_status: SessionStatus::Completed,
            verdict: CompletionVerdict::Complete,
            total_tokens: 52_900,
            total_turns: 9,
            wall_time_seconds: 42,
            nodes_completed: 1,
            nodes_total: 2,
        });
    };
    let backend = TestBackend::new(120, 45);
    let mut terminal = Terminal::new(backend).unwrap();
    let state = live_state(false);
    super::run_live_with_terminal(&mut terminal, state, &channels, worker).unwrap();
    let text = buffer_text(terminal.backend().buffer());
    for expected in [
        "ORIENT",
        "PLAN",
        "EXECUTE",
        "VERIFY",
        "[TOOL]",
        "edit_file",
        "52,900",
        "COMPLETED",
        "beta",
    ] {
        assert!(text.contains(expected), "missing {expected:?}:\n{text}");
    }
}

// T15: degraded small-terminal render wins even with a popup.
#[test]
fn t15_degraded_render_with_popup() {
    let mut state = live_state(false);
    state.popup = Some(PopupState::ImpossibilityDeclared {
        summary: "needs a GPU".to_string(),
    });
    let text = render_text(&state, 59, 20);
    assert!(
        text.contains("Terminal too small"),
        "degraded missing:\n{text}"
    );
    assert!(
        !text.contains("Impossibility"),
        "popup must not draw degraded:\n{text}"
    );
}
