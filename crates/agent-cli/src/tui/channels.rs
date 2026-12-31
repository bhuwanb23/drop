//! Channels between the UI thread and the agent/trace layer.

use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::Instant;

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
    /// Popup y/Enter (or typed "allow" for tier 3): proceed.
    PopupConfirmed,
    /// Popup n/any-other-key: cancel the pending action.
    PopupDenied,
}

/// Channel endpoints shared by the event loop and the tracer.
pub struct TuiChannels {
    pub log_sender: Sender<LogEntry>,
    pub log_receiver: Receiver<LogEntry>,
    pub state_sender: Sender<StateUpdate>,
    pub state_receiver: Receiver<StateUpdate>,
    pub control_sender: mpsc::Sender<ControlMessage>,
    /// Agent-side receiver (popup policy / resume prompts read
    /// it; the TUI only sends). Behind a mutex so the blocking
    /// popup policy can own a clone (sub-phase 3.9).
    pub control_receiver: Arc<Mutex<mpsc::Receiver<ControlMessage>>>,
}

impl TuiChannels {
    pub fn new() -> Self {
        let (log_sender, log_receiver) = mpsc::channel();
        let (state_sender, state_receiver) = mpsc::channel();
        let (control_sender, control_receiver) = mpsc::channel();
        let control_receiver = Arc::new(Mutex::new(control_receiver));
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
    // Control messages are consumed on the agent side (popup
    // policy owns the receiver since 3.9); never drain here.
    changed
}

pub(super) fn phase_rank(phase: Phase) -> u8 {
    match phase {
        Phase::Orient => 0,
        Phase::Plan => 1,
        Phase::Execute => 2,
        Phase::Verify => 3,
    }
}

fn refresh_estimates(state: &mut AppState) {
    let avg = state.avg_tokens_per_turn();
    state.tokens_per_turn = avg;
    state.estimated_remaining_turns = if avg > 0 {
        u32::try_from(state.remaining_tokens() / avg).unwrap_or(u32::MAX)
    } else {
        0
    };
}

fn apply_update(state: &mut AppState, update: StateUpdate) {
    match update {
        StateUpdate::PhaseChanged(phase) => {
            let now = Instant::now();
            let prev = state.current_phase;
            if prev != phase {
                state.phase_transition_flash = Some((prev, now));
                for slot in &mut state.phase_slots {
                    if slot.phase == prev && slot.status == StepStatus::Active {
                        slot.duration_secs =
                            slot.entered_at.map(|t| now.duration_since(t).as_secs());
                        if slot.turns_used.is_none() {
                            slot.turns_used = Some(slot.turn_current);
                        }
                    }
                }
            }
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
                if slot.status == StepStatus::Active && slot.entered_at.is_none() {
                    slot.entered_at = Some(now);
                }
            }
        }
        StateUpdate::Turns {
            current,
            max,
            total,
        } => {
            if total != state.total_turns {
                let delta = state.tokens_used.saturating_sub(state.tokens_at_last_turn);
                if delta > 0 {
                    state.tokens_per_turn_history.push_back(delta);
                    while state.tokens_per_turn_history.len() > 5 {
                        state.tokens_per_turn_history.pop_front();
                    }
                    state.tokens_at_last_turn = state.tokens_used;
                    refresh_estimates(state);
                }
            }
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
        StateUpdate::TokensConsumed {
            used,
            total,
            state: budget_state,
        }
        | StateUpdate::BudgetUpdated {
            used,
            total,
            state: budget_state,
        } => {
            state.tokens_used = u64::from(used);
            // u32::MAX is the fresh-run placeholder budget; keep the
            // configured display budget until the plan budget is
            // adopted at EXECUTE entry (sub-phase 3.9).
            if total != u32::MAX {
                state.token_budget = u64::from(total);
            }
            state.budget_state = budget_state;
            refresh_estimates(state);
        }
        StateUpdate::ModelCallStarted { model_name, .. } => {
            state.model_call_in_progress = true;
            state.current_model = model_name;
        }
        StateUpdate::ModelCallCompleted { .. } => {
            state.model_call_in_progress = false;
        }
        StateUpdate::SessionComplete {
            status,
            nodes_completed,
            nodes_total,
        } => {
            state.session_complete = Some(status);
            state.tdg_done = nodes_completed;
            state.tdg_total = nodes_total;
            let now = Instant::now();
            for slot in &mut state.phase_slots {
                if slot.status == StepStatus::Active {
                    slot.duration_secs = slot.entered_at.map(|t| now.duration_since(t).as_secs());
                    if slot.turns_used.is_none() {
                        slot.turns_used = Some(slot.turn_current);
                    }
                    if status == agent_core::types::SessionStatus::Completed {
                        slot.status = StepStatus::Completed;
                    }
                } else if status == agent_core::types::SessionStatus::Completed {
                    slot.status = StepStatus::Completed;
                    if slot.turns_used.is_none() && slot.turn_current > 0 {
                        slot.turns_used = Some(slot.turn_current);
                    }
                }
            }
        }
        StateUpdate::TdgProgress {
            completed_names,
            current,
            remaining_names,
        } => {
            let total_nodes =
                completed_names.len() + usize::from(current.is_some()) + remaining_names.len();
            state.tdg_done = u32::try_from(completed_names.len()).unwrap_or(u32::MAX);
            state.tdg_total = u32::try_from(total_nodes).unwrap_or(u32::MAX);
            if let Some(name) = &current {
                state.current_entity = name.clone();
            }
            state.tdg_progress = Some(super::state::TdgProgressState {
                total_nodes,
                completed_nodes: completed_names.len(),
                completed_node_names: completed_names,
                current_node_name: current.unwrap_or_default(),
                remaining_node_names: remaining_names,
            });
        }
        StateUpdate::PevgUpdated(score) => {
            let score = f64::from(score);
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
        StateUpdate::ToolEnded { success, .. } => {
            state.active_tool = None;
            if !success {
                state.tool_fail_flash = Some(Instant::now());
            }
        }
        StateUpdate::Entity { name, done, total } => {
            state.current_entity = name;
            state.tdg_done = done;
            state.tdg_total = total;
        }
        StateUpdate::EmbeddingProgress {
            completed,
            total,
            model_name,
        } => {
            state.embedding_coverage = Some((completed, total));
            state.embedding_model = model_name;
        }
        StateUpdate::EmbeddingComplete { model_name, .. } => {
            state.embedding_coverage = None;
            state.embedding_model = model_name;
        }
        StateUpdate::IndexingProgress { .. } => {
            state.indexing_active = true;
        }
        StateUpdate::IndexingComplete { .. } => {
            state.indexing_active = false;
        }
        StateUpdate::ActiveModelChanged {
            tier1,
            tier2,
            tier3,
            embedding,
        } => {
            state.tier_models = super::state::TierModels {
                tier1,
                tier2,
                tier3,
            };
            state.embedding_model = embedding;
        }
        StateUpdate::PopupRequest { kind } => {
            state.popup_input.clear();
            state.popup = Some(super::state::PopupState::from_kind(kind));
        }
        StateUpdate::SimRun {
            overall,
            passed,
            total_ms,
            budget_exceeded,
        } => {
            let mut message = format!("SIM run: {overall} ({passed}/7 pass, {total_ms}ms");
            if budget_exceeded {
                message.push_str(", budget exceeded");
            }
            message.push(')');
            state.append_entry(agent_core::trace::LogEntry::new(
                agent_core::trace::LogTag::Sim,
                message,
            ));
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::super::state::{AppState, TierModels};
    use super::apply_update;
    use agent_core::trace::StateUpdate;

    // Guide T13 (4.2 wiring verification): PEVG updates grow the
    // sparkline history, capped at 10 entries.
    #[test]
    fn pevg_updates_grow_and_cap_history() {
        let mut state = AppState::new(
            "task",
            None,
            "main".to_string(),
            TierModels {
                tier1: "a".to_string(),
                tier2: "b".to_string(),
                tier3: "c".to_string(),
            },
            "emb".to_string(),
            1_000,
            [1, 2, 3, 4],
            false,
        );
        for i in 0..12 {
            apply_update(&mut state, StateUpdate::PevgUpdated(i as f32 / 100.0));
        }
        assert_eq!(state.pevg_history.len(), 10);
        assert_eq!(state.pevg_history.last().copied(), Some(11));
        assert!((state.pevg - 0.11).abs() < 1e-6);
    }
}
