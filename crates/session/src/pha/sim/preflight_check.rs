//! SIM Layer 5 retrospective check (Phase 4.7): pure snapshot
//! read — warns when the loop's drained counters show the same
//! file blocked ≥2 times with the same error type since its last
//! successful edit. Enforcement lives in `preflight_gate`.

use agent_core::types::Phase;

use super::preflight::PreflightConfig;
use super::types::{CheckResult, SIMAction, SIMCheck, SIMContext};

pub struct PreFlightCheck {
    cfg: PreflightConfig,
}

impl PreFlightCheck {
    pub fn new(cfg: PreflightConfig) -> Self {
        Self { cfg }
    }
}

impl SIMCheck for PreFlightCheck {
    fn check(&self, ctx: &SIMContext<'_>) -> CheckResult {
        match &ctx.preflight_repeat {
            Some(repeat) => CheckResult::Warn {
                message: format!(
                    "pre-flight blocked {} edits to {} ({})",
                    repeat.count, repeat.path, repeat.error_type
                ),
                action_taken: SIMAction::InjectedCorrectionHint(format!(
                    "Pre-flight has blocked {} edits to {} with the same {} failure: {}. \
                     Call get_file('{}', full=true) to see the exact current content, \
                     fix the cause, and apply a corrected edit instead of repeating it.",
                    repeat.count, repeat.path, repeat.error_type, repeat.detail, repeat.path
                )),
            },
            None => CheckResult::Pass,
        }
    }

    fn layer_number(&self) -> u8 {
        5
    }

    fn name(&self) -> &str {
        "PreFlight"
    }

    fn is_applicable(&self, ctx: &SIMContext<'_>) -> bool {
        self.cfg.enabled && ctx.current_phase == Phase::Execute
    }
}
