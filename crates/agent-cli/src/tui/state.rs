//! Application state for the TUI.
//!
//! Every field is visible on screen or drives something visible. The skeleton
//! fills the state with static placeholder values. Phase 3 will replace only
//! the values, not the structure.

use agent_core::types::{BudgetState, Phase, TaskComplexity};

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
}

/// All log tag categories. The placeholder log uses a subset; Phase 3 live
/// output can use every variant.
#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogKind {
    Tool,
    Result,
    Fail,
    Sim,
    Eil,
    Bard,
    Budget,
    Phase,
    Info,
    Warn,
    Error,
}

impl LogKind {
    pub fn tag(self) -> &'static str {
        match self {
            LogKind::Tool => "TOOL",
            LogKind::Result => "RESULT",
            LogKind::Fail => "FAIL",
            LogKind::Sim => "SIM",
            LogKind::Eil => "EIL",
            LogKind::Bard => "BARD",
            LogKind::Budget => "BUDGET",
            LogKind::Phase => "PHASE",
            LogKind::Info => "INFO",
            LogKind::Warn => "WARN",
            LogKind::Error => "ERROR",
        }
    }
}

#[derive(Debug, Clone)]
pub struct LogEntry {
    pub timestamp: String,
    pub kind: LogKind,
    pub message: String,
    /// Extra line shown only in verbose mode.
    pub detail: Option<String>,
}

impl LogEntry {
    pub fn new(timestamp: &str, kind: LogKind, message: &str) -> Self {
        Self {
            timestamp: timestamp.to_string(),
            kind,
            message: message.to_string(),
            detail: None,
        }
    }

    pub fn with_detail(mut self, detail: &str) -> Self {
        self.detail = Some(detail.to_string());
        self
    }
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
pub struct TierModels {
    pub tier1: String,
    pub tier2: String,
    pub tier3: String,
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
    pub active_tier: u8,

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
    pub fn placeholder(task: impl Into<String>) -> Self {
        let task = task.into();
        let task = if task.trim().is_empty() {
            "Fix authentication token expiry to use UTC timestamps instead of local time"
                .to_string()
        } else {
            task
        };

        Self {
            session_id: "a3f8c2b1".to_string(),
            branch: "agent/fix-auth-token".to_string(),
            current_phase: Phase::Execute,
            phase_slots: [
                PhaseSlot {
                    phase: Phase::Orient,
                    status: StepStatus::Completed,
                    turns_used: Some(5),
                    turn_current: 0,
                    turn_max: 0,
                },
                PhaseSlot {
                    phase: Phase::Plan,
                    status: StepStatus::Completed,
                    turns_used: Some(3),
                    turn_current: 0,
                    turn_max: 0,
                },
                PhaseSlot {
                    phase: Phase::Execute,
                    status: StepStatus::Active,
                    turns_used: None,
                    turn_current: 7,
                    turn_max: 15,
                },
                PhaseSlot {
                    phase: Phase::Verify,
                    status: StepStatus::Pending,
                    turns_used: None,
                    turn_current: 0,
                    turn_max: 0,
                },
            ],
            turn_current: 7,
            turn_max: 15,
            total_turns: 12,
            tokens_used: 18_500,
            token_budget: 35_000,
            budget_state: BudgetState::Nominal,
            current_entity: "auth::token::validate".to_string(),
            tdg_done: 3,
            tdg_total: 8,
            current_model: "qwen2.5-coder:14b".to_string(),
            tier_models: TierModels {
                tier1: "qwen2.5-coder:3b".to_string(),
                tier2: "qwen2.5-coder:14b".to_string(),
                tier3: "qwen2.5-coder:32b".to_string(),
            },
            active_tier: 2,
            entries: placeholder_entries(),
            scroll_offset: 0,
            auto_follow: true,
            new_entries: 0,
            verbose: false,
            selected_entry: None,
            active_tool: Some("run_tests".to_string()),
            pevg: 0.72,
            pevg_history: vec![45, 52, 61, 68, 70, 65, 72, 72, 71, 72],
            tokens_per_turn: 2_642,
            estimated_remaining_turns: 4,
            task,
            community: "auth-layer".to_string(),
            community_number: 2,
            complexity: TaskComplexity::Moderate,
            error: None,
            show_help: false,
            focus: PanelFocus::Log,
            spinner_frame: 3,
            clock: ClockState {
                time: "14:32:07".to_string(),
                elapsed_secs: 3 * 60 + 42,
            },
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
        self.entries.push(entry);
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

fn placeholder_entries() -> Vec<LogEntry> {
    use LogKind::*;
    vec![
        LogEntry::new(
            "14:31:00",
            Phase,
            "ORIENT complete — TaskPlan produced (8 entities identified)",
        ),
        LogEntry::new(
            "14:31:00",
            Phase,
            "PLAN starting — Tier-2 model: qwen2.5-coder:14b",
        ),
        LogEntry::new("14:31:02", Tool, "get_entity auth::token::validate")
            .with_detail("params: entity=auth::token::validate, include_body=false"),
        LogEntry::new(
            "14:31:02",
            Result,
            "Entity retrieved: fn validate(token: &str) -> Result<Claims>",
        ),
        LogEntry::new("14:31:03", Tool, "get_callers auth::token::validate")
            .with_detail("params: entity=auth::token::validate, limit=20"),
        LogEntry::new(
            "14:31:03",
            Result,
            "3 callers found: api::auth_middleware, api::refresh, tests::test_token",
        ),
        LogEntry::new(
            "14:31:05",
            Phase,
            "PLAN complete — TDG: 8 nodes, 3 parallel groups, Moderate complexity",
        ),
        LogEntry::new(
            "14:31:05",
            Phase,
            "EXECUTE starting — budget: 35,000 tokens, max 15 turns",
        ),
        LogEntry::new("14:31:06", Tool, "get_entity auth::token::validate (body)")
            .with_detail("params: entity=auth::token::validate, include_body=true"),
        LogEntry::new("14:31:07", Tool, "edit_file src/auth/token.rs")
            .with_detail("params: path=src/auth/token.rs, stage=apply_edit"),
        LogEntry::new("14:31:08", Eil, "Stage 2: exact match applied"),
        LogEntry::new(
            "14:31:08",
            Eil,
            "Stage 3: rustfmt applied to modified lines",
        ),
        LogEntry::new("14:31:08", Eil, "Stage 4: no placeholder code detected"),
        LogEntry::new("14:31:08", Result, "edit_file success — 23 lines changed"),
        LogEntry::new(
            "14:31:09",
            Tool,
            "run_tests auth::tests::test_token_validate",
        )
        .with_detail("params: filter=auth::tests::test_token_validate"),
        LogEntry::new(
            "14:31:12",
            Bard,
            "test_token_validate: PASS (was PASS in baseline)",
        ),
        LogEntry::new(
            "14:31:12",
            Bard,
            "test_refresh_token: PASS (was PASS in baseline)",
        ),
        LogEntry::new("14:31:12", Result, "run_tests: 2/2 PASS, 0 NEW_FAILURE"),
        LogEntry::new(
            "14:31:12",
            Sim,
            "Layer 6: CHECKPOINT — solution looks correct, saving",
        ),
        LogEntry::new(
            "14:31:13",
            Info,
            "PEVG: 0.72 — progress healthy, continuing to next node",
        ),
    ]
}
