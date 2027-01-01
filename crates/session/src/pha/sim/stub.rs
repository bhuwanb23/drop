//! Pass-through stub checks (Phase 4.1 chassis). Real checks land in
//! sub-phases 4.2–4.9; until then every layer reports `Pass` so behavior
//! is unchanged while the runner/trace/budget machinery is proven.

use super::flae::AttributionCheck;
use super::mlld::{MlldCheck, MlldConfig};
use super::pevg::PevgConfig;
use super::plan_anchor::{PlanAnchorCheck, PlanAnchorConfig};
use super::preflight::PreflightConfig;
use super::preflight_check::PreFlightCheck;
use super::retry::RetryPolicy;
use super::teccs::{TECCSCheck, TeccsConfig};
use super::types::{CheckResult, SIMCheck, SIMContext};

/// The seven guide layer names, in pipeline order (layers 1–7).
pub const STUB_NAMES: [&str; 7] = [
    "TECCS",
    "FLAE",
    "PlanAnchor",
    "MLLD",
    "PreFlight",
    "GVP",
    "PEIM_MSRP",
];

/// A check that always passes and is always applicable.
pub struct StubCheck {
    layer: u8,
    name: &'static str,
}

impl StubCheck {
    pub fn new(layer: u8, name: &'static str) -> Self {
        Self { layer, name }
    }

    /// The full ordered 7-layer stub pipeline.
    pub fn seven() -> Vec<Box<dyn SIMCheck>> {
        STUB_NAMES
            .iter()
            .enumerate()
            .map(|(i, name)| Box::new(StubCheck::new((i + 1) as u8, name)) as Box<dyn SIMCheck>)
            .collect()
    }

    /// Production pipeline (4.3): real [`TECCSCheck`] at layer 1,
    /// [`AttributionCheck`] at layer 2, [`PlanAnchorCheck`] at
    /// layer 3 (4.5), [`MlldCheck`] at layer 4 (4.6) and
    /// [`PreFlightCheck`] at layer 5 (4.7), Pass stubs elsewhere.
    pub fn pipeline(
        cfg: PevgConfig,
        teccs_cfg: TeccsConfig,
        retry_policy: RetryPolicy,
        anchor_cfg: PlanAnchorConfig,
        mlld_cfg: MlldConfig,
        preflight_cfg: PreflightConfig,
    ) -> Vec<Box<dyn SIMCheck>> {
        let mut checks = Self::seven();
        checks[0] = Box::new(TECCSCheck::new(teccs_cfg));
        checks[1] = Box::new(AttributionCheck::new(cfg, retry_policy));
        checks[2] = Box::new(PlanAnchorCheck::new(anchor_cfg));
        checks[3] = Box::new(MlldCheck::new(mlld_cfg));
        checks[4] = Box::new(PreFlightCheck::new(preflight_cfg));
        checks
    }
}

impl SIMCheck for StubCheck {
    fn check(&self, _ctx: &SIMContext<'_>) -> CheckResult {
        CheckResult::Pass
    }

    fn layer_number(&self) -> u8 {
        self.layer
    }

    fn name(&self) -> &str {
        self.name
    }
}
