//! PEVG (Progress Evidence Value Gate) — weighted progress scoring
//! (Phase 4.2): the guide's signal taxonomy, formula, state bands,
//! and configuration.
//!
//! Note: agent-core `trace/pevg.rs` already owns a counts-based
//! `PevgResult`/`compute_pevg` over DB signal columns (test-only
//! callers today). This session-side weighted engine (`PevgEstimate`)
//! is the guide taxonomy computed from `SIMContext` views; the two
//! coexist and SIM consumes this one.

use agent_core::config::PhasesConfig;

/// Forward signal kinds (guide taxonomy) with their weights.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ForwardSignal {
    NewEntityEdited,
    EntityReEditedSuccessfully,
    VfepLayerAdvanced,
    NewTestRegressionFixed,
    TdgNodeMarkedComplete,
    VfepLayerFirstPass,
}

impl ForwardSignal {
    pub fn weight(&self) -> f32 {
        match self {
            ForwardSignal::NewEntityEdited => 1.0,
            ForwardSignal::EntityReEditedSuccessfully => 0.5,
            ForwardSignal::VfepLayerAdvanced => 2.0,
            ForwardSignal::NewTestRegressionFixed => 2.0,
            ForwardSignal::TdgNodeMarkedComplete => 3.0,
            ForwardSignal::VfepLayerFirstPass => 1.0,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            ForwardSignal::NewEntityEdited => "new_entity_edited",
            ForwardSignal::EntityReEditedSuccessfully => "entity_re_edited_successfully",
            ForwardSignal::VfepLayerAdvanced => "vfep_layer_advanced",
            ForwardSignal::NewTestRegressionFixed => "new_test_regression_fixed",
            ForwardSignal::TdgNodeMarkedComplete => "tdg_node_marked_complete",
            ForwardSignal::VfepLayerFirstPass => "vfep_layer_first_pass",
        }
    }
}

/// Backward signal kinds (guide taxonomy) with their weights.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackwardSignal {
    EntityReverted,
    NewRegressionIntroduced,
    SameExactToolCall,
    SimBlockFired,
    CompileErrorIntroduced,
    EditFileRfeeFailure,
}

impl BackwardSignal {
    pub fn weight(&self) -> f32 {
        match self {
            BackwardSignal::EntityReverted => 2.0,
            BackwardSignal::NewRegressionIntroduced => 3.0,
            BackwardSignal::SameExactToolCall => 1.0,
            BackwardSignal::SimBlockFired => 2.0,
            BackwardSignal::CompileErrorIntroduced => 2.0,
            BackwardSignal::EditFileRfeeFailure => 0.5,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            BackwardSignal::EntityReverted => "entity_reverted",
            BackwardSignal::NewRegressionIntroduced => "new_regression_introduced",
            BackwardSignal::SameExactToolCall => "same_exact_tool_call",
            BackwardSignal::SimBlockFired => "sim_block_fired",
            BackwardSignal::CompileErrorIntroduced => "compile_error_introduced",
            BackwardSignal::EditFileRfeeFailure => "edit_file_rfee_failure",
        }
    }
}

/// PEVG state bands (guide thresholds, configurable).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PevgState {
    Healthy,
    Nominal,
    Degraded,
    Stalled,
}

impl PevgState {
    pub fn as_str(&self) -> &'static str {
        match self {
            PevgState::Healthy => "HEALTHY",
            PevgState::Nominal => "NOMINAL",
            PevgState::Degraded => "DEGRADED",
            PevgState::Stalled => "STALLED",
        }
    }

    pub fn from_label(s: &str) -> Option<Self> {
        match s {
            "HEALTHY" => Some(PevgState::Healthy),
            "NOMINAL" => Some(PevgState::Nominal),
            "DEGRADED" => Some(PevgState::Degraded),
            "STALLED" => Some(PevgState::Stalled),
            _ => None,
        }
    }
}

/// One computed PEVG estimate for a turn (guide `PEVGResult` fields,
/// plus `forward_this_turn` so the loop can update the streak).
#[derive(Debug, Clone, PartialEq)]
pub struct PevgEstimate {
    pub score: f32,
    pub state: PevgState,
    pub forward_signals: u32,
    pub forward_signal_weight: f32,
    pub backward_signals: u32,
    pub backward_signal_weight: f32,
    pub budget_consumption_ratio: f32,
    pub consecutive_no_progress_turns: u32,
    pub dominant_forward_signal: Option<ForwardSignal>,
    pub dominant_backward_signal: Option<BackwardSignal>,
    pub window_turns: u32,
    pub is_trending_up: bool,
    pub is_trending_down: bool,
    /// Whether the latest turn produced any forward signal (drives
    /// the consecutive-no-progress streak update in the loop).
    pub forward_this_turn: bool,
}

impl PevgEstimate {
    /// Partial estimate restored from checkpoint scalars (score +
    /// state only; the full breakdown is recomputed next turn).
    pub fn restored(score: f32, state: PevgState) -> Self {
        Self {
            score,
            state,
            forward_signals: 0,
            forward_signal_weight: 0.0,
            backward_signals: 0,
            backward_signal_weight: 0.0,
            budget_consumption_ratio: 0.0,
            consecutive_no_progress_turns: 0,
            dominant_forward_signal: None,
            dominant_backward_signal: None,
            window_turns: 0,
            is_trending_up: false,
            is_trending_down: false,
            forward_this_turn: false,
        }
    }
}

/// Guide formula over weighted sums:
/// `F / max(1, (B × 2) + (C × T × 0.5) + 1)`, clamped to 0..=1.
pub fn pevg_formula_weighted(
    forward_weight: f32,
    backward_weight: f32,
    budget_ratio: f32,
    consecutive_no_progress: u32,
) -> f32 {
    let denominator =
        (backward_weight * 2.0 + budget_ratio * consecutive_no_progress as f32 * 0.5 + 1.0)
            .max(1.0);
    (forward_weight / denominator).clamp(0.0, 1.0)
}

/// PEVG configuration from `[phases]` (guide defaults).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PevgConfig {
    pub window_turns: u32,
    pub healthy_threshold: f32,
    pub nominal_threshold: f32,
    pub degraded_threshold: f32,
}

impl Default for PevgConfig {
    fn default() -> Self {
        Self {
            window_turns: 5,
            healthy_threshold: 0.70,
            nominal_threshold: 0.45,
            degraded_threshold: 0.20,
        }
    }
}

impl PevgConfig {
    pub fn from_phases(phases: &PhasesConfig) -> Self {
        Self {
            window_turns: phases.pevg_window_turns,
            healthy_threshold: phases.pevg_healthy_threshold,
            nominal_threshold: phases.pevg_nominal_threshold,
            degraded_threshold: phases.pevg_degraded_threshold,
        }
    }

    /// Band for a score under this config's thresholds.
    pub fn state_for(&self, score: f32) -> PevgState {
        if score >= self.healthy_threshold {
            PevgState::Healthy
        } else if score >= self.nominal_threshold {
            PevgState::Nominal
        } else if score >= self.degraded_threshold {
            PevgState::Degraded
        } else {
            PevgState::Stalled
        }
    }
}
