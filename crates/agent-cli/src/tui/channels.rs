//! Channels between the UI thread and the future agent thread.
//!
//! The skeleton creates the channels but has no agent thread yet. Phase 3 will
//! send log entries and state updates through these endpoints.

use std::sync::mpsc::{self, Receiver, Sender};

use agent_core::types::{BudgetState, Phase};

use super::state::{LogEntry, StepStatus};

/// Structured updates from the agent thread to the UI thread.
#[allow(dead_code)]
#[derive(Debug, Clone)]
pub enum StateUpdate {
    PhaseChanged {
        phase: Phase,
        status: StepStatus,
    },
    Turns {
        current: u32,
        max: u32,
        total: u32,
    },
    Tokens {
        used: u64,
        budget: u64,
        state: BudgetState,
    },
    Pveg {
        score: f64,
    },
    Entity {
        name: String,
        done: u32,
        total: u32,
    },
    ActiveTool {
        name: Option<String>,
    },
}

/// Control messages from the UI thread to the agent thread.
#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ControlMessage {
    Stop,
    Pause,
    ToggleVerbose,
}

/// Channel endpoints shared by the event loop and the future worker thread.
pub struct TuiChannels {
    /// Kept for Phase 3. The skeleton has no agent thread to send logs.
    #[allow(dead_code)]
    pub log_sender: Sender<LogEntry>,
    pub log_receiver: Receiver<LogEntry>,
    /// Kept for Phase 3. The skeleton has no agent thread to send updates.
    #[allow(dead_code)]
    pub state_sender: Sender<StateUpdate>,
    pub state_receiver: Receiver<StateUpdate>,
    /// Kept for Phase 3. Nothing reads it yet.
    #[allow(dead_code)]
    pub control_sender: Sender<ControlMessage>,
    pub control_receiver: Receiver<ControlMessage>,
}

impl TuiChannels {
    pub fn new() -> Self {
        let (log_sender, log_receiver) = mpsc::channel();
        let (state_sender, state_receiver) = mpsc::channel();
        let (control_sender, control_receiver) = mpsc::channel();
        Self {
            log_sender,
            log_receiver,
            state_sender,
            state_receiver,
            control_sender,
            control_receiver,
        }
    }
}

impl Default for TuiChannels {
    fn default() -> Self {
        Self::new()
    }
}

/// Apply all queued channel messages to the state. Returns true if anything
/// changed and a redraw is needed.
pub fn drain_channels(state: &mut super::state::AppState, channels: &TuiChannels) -> bool {
    let mut changed = false;
    while let Ok(entry) = channels.log_receiver.try_recv() {
        state.append_entry(entry);
        changed = true;
    }
    while let Ok(update) = channels.state_receiver.try_recv() {
        apply_update(state, update);
        changed = true;
    }
    // Phase 3 will consume control messages on the agent side.
    while channels.control_receiver.try_recv().is_ok() {}
    changed
}

fn apply_update(state: &mut super::state::AppState, update: StateUpdate) {
    match update {
        StateUpdate::PhaseChanged { phase, status } => {
            state.current_phase = phase;
            if let Some(slot) = state.phase_slots.iter_mut().find(|s| s.phase == phase) {
                slot.status = status;
            }
        }
        StateUpdate::Turns {
            current,
            max,
            total,
        } => {
            state.turn_current = current;
            state.turn_max = max;
            state.total_turns = total;
            if let Some(slot) = state
                .phase_slots
                .iter_mut()
                .find(|s| s.phase == state.current_phase)
            {
                slot.turn_current = current;
                slot.turn_max = max;
            }
        }
        StateUpdate::Tokens {
            used,
            budget,
            state: budget_state,
        } => {
            state.tokens_used = used;
            state.token_budget = budget;
            state.budget_state = budget_state;
        }
        StateUpdate::Pveg { score } => {
            state.pevg = score;
            let value = (score.clamp(0.0, 1.0) * 100.0).round() as u64;
            state.pevg_history.push(value);
            if state.pevg_history.len() > 10 {
                state.pevg_history.remove(0);
            }
        }
        StateUpdate::Entity { name, done, total } => {
            state.current_entity = name;
            state.tdg_done = done;
            state.tdg_total = total;
        }
        StateUpdate::ActiveTool { name } => {
            state.active_tool = name;
        }
    }
}
