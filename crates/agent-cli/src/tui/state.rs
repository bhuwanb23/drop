//! Application state for the TUI.
//!
//! Every field is visible on screen or drives something visible.
//! Sub-phase 3.9: values arrive live from the session worker via
//! `StateUpdate`s (see `channels`); `AppState::new` zeroes the
//! meters and `seed_from_resumed` restores checkpoint counters.

use std::collections::VecDeque;
use std::time::Instant;

use agent_core::trace::LogEntry;
use agent_core::types::{BudgetState, BudgetTracker, Phase, SessionStatus, TaskComplexity};

pub use super::state_types::{tier_for_phase, PopupState, TdgProgressState, TierModels};

pub const SPINNER_FRAMES: [&str; 10] = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepStatus {
    Pending,
    Active,
    Completed,
}

#[derive(Debug, Clone)]
pub struct PhaseSlot {
    pub phase: Phase,
    pub status: StepStatus,
    /// Turns used by a completed phase.
    pub turns_used: Option<u32>,
    /// Current turn in the active phase.
    pub turn_current: u32,
    /// Maximum turns for the active phase.
    pub turn_max: u32,
    /// Entered-at instant for duration display (live data, 3.9).
    pub entered_at: Option<Instant>,
    /// Wall seconds spent in this phase (stamped on completion).
    pub duration_secs: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PanelFocus {
    Log,
    Info,
}

impl PanelFocus {
    pub fn next(self) -> Self {
        match self {
            PanelFocus::Log => PanelFocus::Info,
            PanelFocus::Info => PanelFocus::Log,
        }
    }
}

#[derive(Debug, Clone)]
pub struct ClockState {
    /// Wall-clock time, HH:MM:SS.
    pub time: String,
    /// Seconds since the session started.
    pub elapsed_secs: u64,
}

#[derive(Debug, Clone)]
pub struct AppState {
    pub session_id: String,
    pub branch: String,
    pub current_phase: Phase,
    pub phase_slots: [PhaseSlot; 4],

    pub turn_current: u32,
    pub turn_max: u32,
    pub total_turns: u32,

    pub tokens_used: u64,
    pub token_budget: u64,
    pub budget_state: BudgetState,

    pub current_entity: String,
    pub tdg_done: u32,
    pub tdg_total: u32,

    pub current_model: String,
    pub tier_models: TierModels,

    pub entries: Vec<LogEntry>,
    /// Scroll offset in lines from the bottom. 0 means auto-follow.
    pub scroll_offset: usize,
    pub auto_follow: bool,
    pub new_entries: usize,
    pub verbose: bool,
    /// Index of the log entry clicked with the mouse.
    pub selected_entry: Option<usize>,

    pub active_tool: Option<String>,
    pub pevg: f64,
    pub pevg_history: Vec<u64>,
    pub tokens_per_turn: u64,
    pub estimated_remaining_turns: u32,

    // Live-data fields (sub-phase 3.9).
    pub model_call_in_progress: bool,
    /// Set when a tool call ends in failure; red flash ~300ms.
    pub tool_fail_flash: Option<Instant>,
    pub embedding_model: String,
    /// `(embedded, total)` while the population pass runs.
    pub embedding_coverage: Option<(u32, u32)>,
    pub indexing_active: bool,
    pub tdg_progress: Option<TdgProgressState>,
    pub is_resumed: bool,
    pub popup: Option<PopupState>,
    /// Tier-3 typed-confirmation input buffer.
    pub popup_input: String,
    pub session_complete: Option<SessionStatus>,
    /// Per-turn token deltas (last 5) for averages/estimates.
    pub tokens_per_turn_history: VecDeque<u64>,
    /// Token snapshot at the last observed turn increment.
    pub tokens_at_last_turn: u64,
    pub last_append_at: Option<Instant>,
    /// `(completed_phase, instant)` flash on phase transition.
    pub phase_transition_flash: Option<(Phase, Instant)>,

    pub task: String,
    pub community: String,
    pub community_number: u32,
    pub complexity: TaskComplexity,

    pub error: Option<String>,
    /// Help popup is open. This is the only popup in the skeleton.
    pub show_help: bool,
    pub focus: PanelFocus,
    pub spinner_frame: usize,
    pub clock: ClockState,
}

impl AppState {
    /// Static placeholder state for the skeleton. `task` comes from the CLI.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        task: impl Into<String>,
        session_id: Option<String>,
        branch: String,
        tier_models: TierModels,
        embedding_model: String,
        token_budget: u64,
        phase_maxes: [u8; 4],
        is_resumed: bool,
    ) -> Self {
        let slot = |phase: Phase, status: StepStatus, max: u8| PhaseSlot {
            phase,
            status,
            turns_used: None,
            turn_current: 0,
            turn_max: u32::from(max),
            entered_at: if status == StepStatus::Active {
                Some(Instant::now())
            } else {
                None
            },
            duration_secs: None,
        };
        let current_model = tier_models.tier1.clone();
        Self {
            session_id: session_id.unwrap_or_default(),
            branch,
            current_phase: Phase::Orient,
            phase_slots: [
                slot(Phase::Orient, StepStatus::Active, phase_maxes[0]),
                slot(Phase::Plan, StepStatus::Pending, phase_maxes[1]),
                slot(Phase::Execute, StepStatus::Pending, phase_maxes[2]),
                slot(Phase::Verify, StepStatus::Pending, phase_maxes[3]),
            ],
            turn_current: 0,
            turn_max: u32::from(phase_maxes[0]),
            total_turns: 0,
            tokens_used: 0,
            token_budget,
            budget_state: BudgetState::Nominal,
            current_entity: String::new(),
            tdg_done: 0,
            tdg_total: 0,
            current_model,
            tier_models,
            entries: Vec::new(),
            scroll_offset: 0,
            auto_follow: true,
            new_entries: 0,
            verbose: false,
            selected_entry: None,
            active_tool: None,
            pevg: 0.0,
            pevg_history: Vec::new(),
            tokens_per_turn: 0,
            estimated_remaining_turns: 0,
            model_call_in_progress: false,
            tool_fail_flash: None,
            embedding_model,
            embedding_coverage: None,
            indexing_active: false,
            tdg_progress: None,
            is_resumed,
            popup: None,
            popup_input: String::new(),
            session_complete: None,
            tokens_per_turn_history: VecDeque::new(),
            tokens_at_last_turn: 0,
            last_append_at: None,
            phase_transition_flash: None,
            task: task.into(),
            community: String::new(),
            community_number: 0,
            complexity: TaskComplexity::Simple,
            error: None,
            show_help: false,
            focus: PanelFocus::Log,
            spinner_frame: 0,
            clock: ClockState {
                time: String::new(),
                elapsed_secs: 0,
            },
        }
    }

    /// Seed display state from a resumed session's restored
    /// machine (sub-phase 3.9): prior phases completed with
    /// their turn counts, current counters/tokens/TDG filled.
    pub fn seed_from_resumed(
        &mut self,
        state: &session::pha::PhaseStateMachine,
        budget: &BudgetTracker,
    ) {
        self.is_resumed = true;
        self.current_phase = state.current_phase;
        let rank = super::channels::phase_rank(state.current_phase);
        for slot in &mut self.phase_slots {
            slot.turn_max = u32::from(state.phase_limits.max_for(slot.phase));
            slot.turn_current = u32::from(state.turn_counters.turns_for(slot.phase));
            let slot_rank = super::channels::phase_rank(slot.phase);
            slot.status = if slot.phase == state.current_phase {
                StepStatus::Active
            } else if slot_rank < rank {
                StepStatus::Completed
            } else {
                StepStatus::Pending
            };
            if slot.status == StepStatus::Completed {
                slot.turns_used = Some(slot.turn_current);
            }
            if slot.status == StepStatus::Active && slot.entered_at.is_none() {
                slot.entered_at = Some(Instant::now());
            }
        }
        self.turn_current = u32::from(state.turn_counters.turns_for(state.current_phase));
        self.turn_max = u32::from(state.phase_limits.max_for(state.current_phase));
        self.total_turns = state.turn_counters.total();
        self.tokens_used = u64::from(budget.tokens_used);
        self.token_budget = u64::from(budget.task_budget);
        self.budget_state = budget.current_state;
        self.tokens_at_last_turn = self.tokens_used;
        if let Some(plan) = &state.plan_state.task_plan_full {
            let name_of = |id: agent_core::types::NodeId| {
                plan.nodes
                    .iter()
                    .find(|n| n.node_id == id)
                    .map_or_else(String::new, |n| n.qualified_name.clone())
            };
            let completed_names: Vec<String> = plan
                .topological_order
                .iter()
                .filter(|id| state.execute_state.completed_node_ids.contains(id))
                .map(|id| name_of(*id))
                .collect();
            let current = plan
                .topological_order
                .get(state.execute_state.current_node_index)
                .map(|id| name_of(*id));
            let remaining_names: Vec<String> = plan
                .topological_order
                .iter()
                .enumerate()
                .filter(|(pos, id)| {
                    *pos > state.execute_state.current_node_index
                        && !state.execute_state.completed_node_ids.contains(id)
                })
                .map(|(_, id)| name_of(*id))
                .collect();
            self.tdg_done = u32::try_from(completed_names.len()).unwrap_or(u32::MAX);
            self.tdg_total = u32::try_from(plan.topological_order.len()).unwrap_or(u32::MAX);
            if let Some(current_name) = &current {
                self.current_entity = current_name.clone();
            }
            self.tdg_progress = Some(TdgProgressState {
                total_nodes: plan.topological_order.len(),
                completed_nodes: completed_names.len(),
                completed_node_names: completed_names,
                current_node_name: current.unwrap_or_default(),
                remaining_node_names: remaining_names,
            });
        }
    }

    /// Average tokens per turn over the last 5 recorded turns.
    pub fn avg_tokens_per_turn(&self) -> u64 {
        if self.tokens_per_turn_history.is_empty() {
            0
        } else {
            self.tokens_per_turn_history.iter().sum::<u64>()
                / self.tokens_per_turn_history.len() as u64
        }
    }

    pub fn budget_ratio(&self) -> f64 {
        if self.token_budget == 0 {
            0.0
        } else {
            (self.tokens_used as f64 / self.token_budget as f64).clamp(0.0, 1.0)
        }
    }

    pub fn budget_percent(&self) -> f64 {
        if self.token_budget == 0 {
            0.0
        } else {
            self.tokens_used as f64 / self.token_budget as f64 * 100.0
        }
    }

    pub fn remaining_tokens(&self) -> u64 {
        self.token_budget.saturating_sub(self.tokens_used)
    }

    /// Spinner frame advances only while a phase is active.
    pub fn tick(&mut self, time_label: &str, elapsed_secs: u64) {
        let has_active = self
            .phase_slots
            .iter()
            .any(|slot| slot.status == StepStatus::Active);
        if has_active {
            self.spinner_frame = (self.spinner_frame + 1) % SPINNER_FRAMES.len();
        }
        self.clock.time = time_label.to_string();
        self.clock.elapsed_secs = elapsed_secs;
    }

    pub fn scroll_up(&mut self, lines: usize) {
        self.scroll_offset = self.scroll_offset.saturating_add(lines);
        self.auto_follow = false;
    }

    pub fn scroll_down(&mut self, lines: usize) {
        self.scroll_offset = self.scroll_offset.saturating_sub(lines);
        if self.scroll_offset == 0 {
            self.auto_follow = true;
            self.new_entries = 0;
        }
    }

    pub fn jump_home(&mut self) {
        // Two lines per entry covers verbose detail lines.
        self.scroll_offset = self.entries.len().saturating_mul(2);
        self.auto_follow = false;
    }

    pub fn jump_end(&mut self) {
        self.scroll_offset = 0;
        self.auto_follow = true;
        self.new_entries = 0;
    }

    pub fn append_entry(&mut self, entry: LogEntry) {
        if !self.auto_follow || self.scroll_offset > 0 {
            self.new_entries += 1;
        }
        self.last_append_at = Some(Instant::now());
        self.entries.push(entry);
        // Cap the log at 1,000 entries (evict oldest).
        if self.entries.len() > 1000 {
            let excess = self.entries.len() - 1000;
            self.entries.drain(0..excess);
        }
    }

    pub fn toggle_verbose(&mut self) {
        self.verbose = !self.verbose;
    }

    pub fn toggle_help(&mut self) {
        self.show_help = !self.show_help;
    }

    pub fn cycle_focus(&mut self) {
        self.focus = self.focus.next();
    }
}
