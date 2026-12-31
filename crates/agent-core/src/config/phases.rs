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
            max_tool_calls_per_turn: 10,
            plan_max_correction_attempts: 3,
        }
    }
}
