//! Layer 4 (MLLD) loop detection configuration (Phase 4.6).
//! [`MlldCheck`] is the pure checker; detection reads the ctx
//! snapshots (loop window, PEVG state, counters) and reports via
//! `CheckResult` plus the `loop_signal` sidecar.

use agent_core::config::PhasesConfig;
use agent_core::types::primitives::Phase;

use super::types::{CheckResult, SIMCheck, SIMContext};

/// Loop-detection configuration: how many recent EXECUTE turns the
/// detector scans. Thresholds (repeat counts, cosine cut, streak
/// lengths) are code constants per the guide's fixed tables.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MlldConfig {
    pub window_turns: u8,
}

impl Default for MlldConfig {
    fn default() -> Self {
        Self { window_turns: 10 }
    }
}

impl MlldConfig {
    pub fn from_phases(phases: &PhasesConfig) -> Self {
        Self {
            window_turns: phases.loop_detection_window_turns,
        }
    }
}

/// Layer 4 loop-detection check (4.6). Detection logic:
/// [`super::mlld_detect`].
pub struct MlldCheck {
    cfg: MlldConfig,
}

impl MlldCheck {
    pub fn new(cfg: MlldConfig) -> Self {
        Self { cfg }
    }

    pub fn config(&self) -> MlldConfig {
        self.cfg
    }
}

impl SIMCheck for MlldCheck {
    fn check(&self, ctx: &SIMContext<'_>) -> CheckResult {
        super::mlld_detect::evaluate(ctx, self.cfg)
    }

    fn check_full(&self, ctx: &SIMContext<'_>) -> super::types::CheckOutcome {
        super::mlld_detect::evaluate_full(ctx, self.cfg)
    }

    fn layer_number(&self) -> u8 {
        4
    }

    fn name(&self) -> &str {
        "MLLD"
    }

    fn is_applicable(&self, ctx: &SIMContext<'_>) -> bool {
        ctx.current_phase == Phase::Execute
    }
}
