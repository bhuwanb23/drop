use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PhasesConfig {
    pub orient_max_turns: u8,
    pub plan_max_turns: u8,
    pub execute_max_turns: u8,
    pub verify_max_turns: u8,
    pub orient_context_tokens: u32,
    pub plan_context_tokens: u32,
    pub execute_context_tokens: u32,
    pub verify_context_tokens: u32,
    pub checkpoint_interval_turns: u8,
    /// Time budget (ms) for the per-turn SIM pipeline (4.1).
    pub sim_budget_ms: u32,
    /// PEVG lookback window in turns (4.2).
    pub pevg_window_turns: u32,
    /// PEVG score at/above which state is HEALTHY (4.2).
    pub pevg_healthy_threshold: f32,
    /// PEVG score at/above which state is NOMINAL (4.2).
    pub pevg_nominal_threshold: f32,
    /// PEVG score at/above which state is DEGRADED (below: STALLED) (4.2).
    pub pevg_degraded_threshold: f32,
    /// Previous-turn PEVG at/above which TECCS treats a ≥0.2 rise
    /// as a checkpoint-worthy spike (4.3).
    pub checkpoint_high_pevg_threshold: f32,
    /// Minimum turns between TECCS checkpoints (cooldown; the
    /// first-all-tests-pass trigger overrides it) (4.3).
    pub checkpoint_min_interval_turns: u8,
    /// Max model-tier escalations per TDG node (4.4 retry rule).
    pub flae_max_retries_per_node: u8,
    /// Max model-tier escalations per session (4.4 retry rule).
    pub flae_max_retries_per_session: u8,
    /// Turns to hold an escalated tier before reverting (4.4).
    pub flae_escalation_cooldown_turns: u8,
    /// Consecutive drift turns before Layer 3 trims history (4.5);
    /// 0 disables the trim rung.
    pub anchor_trim_after_turns: u8,
    /// Consecutive drift turns before Layer 3 Blocks (4.5);
    /// 0 disables the Block rung.
    pub anchor_block_after_turns: u8,
    /// Messages removed by one Layer-3 history trim (4.5).
    pub anchor_trim_messages: u16,
    /// EXECUTE-turn window Layer 4 scans for loop patterns (4.6).
    pub loop_detection_window_turns: u8,
    /// Master switch for the Layer-5 pre-flight edit gate (4.7);
    /// false disables prospective edit checking entirely.
    pub preflight_enabled: bool,
    /// Hard timeout for one pre-flight lint subprocess run (4.7).
    pub preflight_lint_timeout_ms: u32,
    /// Max tool-call rounds per turn before tools are withheld (2.4).
    pub max_tool_calls_per_turn: u32,
    /// Max structured-output correction attempts per PLAN call (2.5);
    /// 0 disables corrections (extraction fallback runs immediately).
    pub plan_max_correction_attempts: u32,
}

impl Default for PhasesConfig {
    fn default() -> Self {
        Self {
            orient_max_turns: 5,
            plan_max_turns: 3,
            execute_max_turns: 15,
            verify_max_turns: 2,
            orient_context_tokens: 8000,
            plan_context_tokens: 12000,
            execute_context_tokens: 16000,
            verify_context_tokens: 4000,
            checkpoint_interval_turns: 3,
            sim_budget_ms: 100,
            pevg_window_turns: 5,
            pevg_healthy_threshold: 0.70,
            pevg_nominal_threshold: 0.45,
            pevg_degraded_threshold: 0.20,
            checkpoint_high_pevg_threshold: 0.80,
            checkpoint_min_interval_turns: 1,
            flae_max_retries_per_node: 2,
            flae_max_retries_per_session: 4,
            flae_escalation_cooldown_turns: 1,
            anchor_trim_after_turns: 3,
            anchor_block_after_turns: 5,
            anchor_trim_messages: 10,
            loop_detection_window_turns: 10,
            preflight_enabled: true,
            preflight_lint_timeout_ms: 2000,
            max_tool_calls_per_turn: 10,
            plan_max_correction_attempts: 3,
        }
    }
}
