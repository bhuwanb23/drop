//! Channels between the UI thread and the agent/trace layer.

use std::sync::mpsc::{self, Receiver, Sender};

use agent_core::trace::{LogEntry, StateUpdate};
use agent_core::types::Phase;

use super::state::{AppState, StepStatus};

/// Control messages from the UI thread to the agent thread.
#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ControlMessage {
    Stop,
    Pause,
    ToggleVerbose,
}

/// Channel endpoints shared by the event loop and the tracer.
pub struct TuiChannels {
    pub log_sender: Sender<LogEntry>,
    pub log_receiver: Receiver<LogEntry>,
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
pub fn drain_channels(state: &mut AppState, channels: &TuiChannels) -> bool {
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

fn phase_rank(phase: Phase) -> u8 {
    match phase {
        Phase::Orient => 0,
        Phase::Plan => 1,
        Phase::Execute => 2,
        Phase::Verify => 3,
    }
}

fn apply_update(state: &mut AppState, update: StateUpdate) {
    match update {
        StateUpdate::PhaseChanged(phase) => {
            state.current_phase = phase;
            let rank = phase_rank(phase);
            for slot in &mut state.phase_slots {
                let slot_rank = phase_rank(slot.phase);
                slot.status = if slot.phase == phase {
                    StepStatus::Active
                } else if slot_rank < rank {
                    StepStatus::Completed
                } else {
                    StepStatus::Pending
                };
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
        StateUpdate::BudgetUpdated {
            used,
            total,
            state: budget_state,
        } => {
            state.tokens_used = used as u64;
            state.token_budget = total as u64;
            state.budget_state = budget_state;
        }
        StateUpdate::PevgUpdated(score) => {
            let score = score as f64;
            state.pevg = score;
            let value = (score.clamp(0.0, 1.0) * 100.0).round() as u64;
            state.pevg_history.push(value);
            if state.pevg_history.len() > 10 {
                state.pevg_history.remove(0);
            }
        }
        StateUpdate::ToolStarted(name) => {
            state.active_tool = Some(name);
        }
        StateUpdate::ToolEnded => {
            state.active_tool = None;
        }
        StateUpdate::Entity { name, done, total } => {
            state.current_entity = name;
            state.tdg_done = done;
            state.tdg_total = total;
        }
    }
}
