//! [`SIMRunner`] — the ordered 7-layer SIM pipeline (Phase 4.1).
//!
//! Per EXECUTE turn the runner executes each layer in order under a
//! millisecond budget ([`crate::pha::sim`] config `sim_budget_ms`):
//!
//! - budget exhausted before a layer → that layer and the rest are
//!   `Skipped(BudgetExceeded)` (soft skip; the turn proceeds);
//! - `is_applicable() == false` → `Skipped(NotApplicable)`;
//! - `Block` → hard short-circuit: remaining layers are
//!   `Skipped(HardShortCircuit)` and the loop injects the instruction
//!   instead of calling the model this turn;
//! - `Warn` → mapped to a [`ContextModification`] (later layers still
//!   run); `Checkpoint` → overall `Checkpoint` (later layers still run).
//!
//! Recording: one aggregate `SimRunCompleted` trace event per run plus
//! one per-layer `SimCheckRan` for every non-Pass, non-Skipped layer.
//! Layer 2's PEVG/attribution sidecar (4.2) is aggregated into the
//! verdict, sent as `StateUpdate::PevgUpdated`, written to the
//! aggregate's `pevg_score`, and rebound into the context so layers
//! 3–7 read it via `SIMContext.last_pevg_result`. TUI/CI log lines
//! are produced by the tracer's `format_log` from these events.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;
use std::time::Instant;

use agent_core::trace::event::{SimLayerTrace, SimVerdict, TraceEvent};
use agent_core::trace::{StateUpdate, Tracer};

use super::mlld::MlldConfig;
use super::pevg::{PevgConfig, PevgEstimate};
use super::plan_anchor::PlanAnchorConfig;
use super::preflight::PreflightConfig;
use super::retry::RetryPolicy;
use super::stub::StubCheck;
use super::teccs::TeccsConfig;
use super::types::{
    CheckResult, ContextModification, FailureLayer, LoopSignal, SIMAction, SIMCheck, SIMContext,
    SimOutcome, SimRunVerdict, SkipReason, FROZEN_SOLUTION_HINT,
};

pub struct SIMRunner {
    tracer: Arc<Tracer>,
    checks: Vec<Box<dyn SIMCheck>>,
    budget_ms: u32,
    checkpoint_interval: u8,
    pevg_cfg: PevgConfig,
    teccs_cfg: TeccsConfig,
    retry_policy: RetryPolicy,
    anchor_config: PlanAnchorConfig,
    mlld_config: MlldConfig,
    preflight_config: PreflightConfig,
    last_checkpoint_turn: AtomicU32,
}

impl SIMRunner {
    /// Production pipeline (4.3): real TECCS at layer 1, FLAE at
    /// layer 2, PlanAnchor at layer 3 (4.5), MLLD at layer 4 (4.6),
    /// PreFlight at layer 5 (4.7), Pass stubs elsewhere. (The 4.1
    /// all-stub pipeline remains `StubCheck::seven`.)
    #[allow(clippy::too_many_arguments)] // one config per real layer (4.2–4.7)
    pub fn with_stubs(
        tracer: Arc<Tracer>,
        budget_ms: u32,
        checkpoint_interval: u8,
        pevg_cfg: PevgConfig,
        teccs_cfg: TeccsConfig,
        retry_policy: RetryPolicy,
        anchor_config: PlanAnchorConfig,
        mlld_config: MlldConfig,
        preflight_config: PreflightConfig,
    ) -> Self {
        Self {
            tracer,
            checks: StubCheck::pipeline(
                pevg_cfg,
                teccs_cfg,
                retry_policy,
                anchor_config,
                mlld_config,
                preflight_config.clone(),
            ),
            budget_ms,
            checkpoint_interval,
            pevg_cfg,
            teccs_cfg,
            retry_policy,
            anchor_config,
            mlld_config,
            preflight_config,
            last_checkpoint_turn: AtomicU32::new(0),
        }
    }

    /// Runner over caller-supplied checks. Validates exactly 7 layers in
    /// ascending `layer_number` order 1..=7.
    #[allow(clippy::too_many_arguments)] // one config per real layer (4.2–4.7)
    pub fn with_checks(
        checks: Vec<Box<dyn SIMCheck>>,
        tracer: Arc<Tracer>,
        budget_ms: u32,
        checkpoint_interval: u8,
        pevg_cfg: PevgConfig,
        teccs_cfg: TeccsConfig,
        retry_policy: RetryPolicy,
        anchor_config: PlanAnchorConfig,
        mlld_config: MlldConfig,
        preflight_config: PreflightConfig,
    ) -> Result<Self, String> {
        if checks.len() != 7 {
            return Err(format!(
                "SIM pipeline requires exactly 7 layers, got {}",
                checks.len()
            ));
        }
        for (i, check) in checks.iter().enumerate() {
            let expected = (i + 1) as u8;
            if check.layer_number() != expected {
                return Err(format!(
                    "SIM layer {} out of order: expected layer_number {expected}, got {} ({})",
                    i + 1,
                    check.layer_number(),
                    check.name()
                ));
            }
        }
        Ok(Self {
            tracer,
            checks,
            budget_ms,
            checkpoint_interval,
            pevg_cfg,
            teccs_cfg,
            retry_policy,
            anchor_config,
            mlld_config,
            preflight_config,
            last_checkpoint_turn: AtomicU32::new(0),
        })
    }

    pub fn pevg_config(&self) -> PevgConfig {
        self.pevg_cfg
    }

    pub fn teccs_config(&self) -> TeccsConfig {
        self.teccs_cfg
    }

    pub fn retry_policy(&self) -> RetryPolicy {
        self.retry_policy
    }

    pub fn anchor_config(&self) -> PlanAnchorConfig {
        self.anchor_config
    }

    pub fn mlld_config(&self) -> MlldConfig {
        self.mlld_config
    }

    pub fn preflight_config(&self) -> &PreflightConfig {
        &self.preflight_config
    }

    pub fn budget_ms(&self) -> u32 {
        self.budget_ms
    }

    pub fn checkpoint_interval(&self) -> u8 {
        self.checkpoint_interval
    }

    /// Record that a checkpoint was written at `turn` (by SIM or by the
    /// loop's own transition/budget-critical writes), so the next
    /// context sees an accurate `last_checkpoint_turn`.
    pub fn note_checkpoint(&self, turn: u32) {
        self.last_checkpoint_turn.store(turn, Ordering::Relaxed);
    }

    pub fn last_checkpoint_turn(&self) -> u32 {
        self.last_checkpoint_turn.load(Ordering::Relaxed)
    }

    /// Run the pipeline once against `ctx` and return the aggregate
    /// verdict (also recorded to the trace).
    pub fn run(&self, ctx: &SIMContext<'_>) -> SimRunVerdict {
        let start = Instant::now();
        let budget_us = u64::from(self.budget_ms) * 1000;
        let mut results: [CheckResult; 7] = std::array::from_fn(|_| CheckResult::Skipped {
            reason: SkipReason::HardShortCircuit,
        });
        let mut layer_trace: Vec<SimLayerTrace> = Vec::with_capacity(7);
        let mut modifications: Vec<ContextModification> = Vec::new();
        let mut overall = SimOutcome::Proceed;
        let mut budget_exceeded = false;
        let mut blocked = false;
        let mut verdict_pevg: Option<PevgEstimate> = None;
        let mut verdict_attribution: Option<FailureLayer> = None;
        let mut loop_signal: Option<LoopSignal> = None;
        let mut rebound_ctx: Option<SIMContext<'_>> = None;

        for (i, check) in self.checks.iter().enumerate() {
            // Once a layer (FLAE, layer 2) has produced a PEVG
            // estimate, remaining layers read it via a rebound
            // context (4.2 two-phase runner).
            let active_ctx: &SIMContext<'_> = rebound_ctx.as_ref().unwrap_or(ctx);
            let (result, duration_ms, sidecar_pevg, sidecar_attribution) = if blocked {
                (
                    CheckResult::Skipped {
                        reason: SkipReason::HardShortCircuit,
                    },
                    0,
                    None,
                    None,
                )
            } else if start.elapsed().as_micros() as u64 >= budget_us {
                budget_exceeded = true;
                (
                    CheckResult::Skipped {
                        reason: SkipReason::BudgetExceeded,
                    },
                    0,
                    None,
                    None,
                )
            } else if !check.is_applicable(active_ctx) {
                (
                    CheckResult::Skipped {
                        reason: SkipReason::NotApplicable,
                    },
                    0,
                    None,
                    None,
                )
            } else {
                let t = Instant::now();
                let outcome = check.check_full(active_ctx);
                if outcome.loop_signal.is_some() && loop_signal.is_none() {
                    loop_signal = outcome.loop_signal;
                }
                (
                    outcome.result,
                    t.elapsed().as_millis() as u64,
                    outcome.pevg,
                    outcome.attribution,
                )
            };

            // Capture Layer 2 retry counters before the rebind
            // below replaces `rebound_ctx` (borrow discipline).
            let flae_counts = if check.layer_number() == 2 {
                Some((
                    u32::from(active_ctx.retry_count_this_node),
                    u32::from(active_ctx.retry_count_this_session),
                ))
            } else {
                None
            };

            match &result {
                CheckResult::Block { .. } => {
                    overall = SimOutcome::BlockThisTurn;
                    blocked = true;
                }
                CheckResult::Warn { action_taken, .. } => {
                    if let Some(m) = map_action(action_taken) {
                        modifications.push(m);
                    }
                    if overall == SimOutcome::Proceed {
                        overall = SimOutcome::ProceedWithModification;
                    }
                }
                CheckResult::Checkpoint {
                    frozen_solution_detected,
                    ..
                } => {
                    if *frozen_solution_detected {
                        modifications.push(ContextModification::InjectCorrectionHint(
                            FROZEN_SOLUTION_HINT.to_string(),
                        ));
                    }
                    if overall != SimOutcome::BlockThisTurn {
                        overall = SimOutcome::Checkpoint;
                    }
                }
                _ => {}
            }

            // FLAE sidecar: aggregate, notify the TUI meter, and
            // rebind the context for the layers that follow.
            if let Some(pevg) = &sidecar_pevg {
                verdict_pevg = Some(pevg.clone());
                verdict_attribution = sidecar_attribution;
                self.tracer.send_state(StateUpdate::PevgUpdated(pevg.score));
                if rebound_ctx.is_none() {
                    // 4.4: Layers 3–7 also read this turn's FLAE
                    // attribution, not only the previous turn's.
                    let rebound = ctx.with_last_pevg(Some(pevg.clone()));
                    rebound_ctx = Some(rebound.with_last_attribution(sidecar_attribution));
                }
            }

            // 4.4: Layer 2 rows carry attribution + retry-rule
            // counters (entering-turn ctx snapshot) and the
            // escalation target when the retry rule fires.
            let is_flae = check.layer_number() == 2;
            layer_trace.push(SimLayerTrace {
                layer: check.layer_number(),
                name: check.name().to_string(),
                verdict: result.verdict_str().to_string(),
                message: result.message().map(str::to_string),
                action_taken: result.action().and_then(|a| a.as_str()),
                duration_ms,
                attribution: if is_flae {
                    sidecar_attribution.map(|a| a.as_str().to_string())
                } else {
                    None
                },
                retry_count_this_node: flae_counts.map(|(n, _)| n),
                retry_count_this_session: flae_counts.map(|(_, s)| s),
                escalation_target_tier: match result.action() {
                    Some(SIMAction::EscalateModelTier { to_tier, .. }) => Some(*to_tier),
                    _ => None,
                },
            });
            if i < 7 {
                results[i] = result.clone();
            }

            // Per-layer trace + TUI entry for executed non-Pass layers.
            // The layer's own sidecar score wins; otherwise the turn
            // aggregate computed so far (0.0 before FLAE runs).
            let layer_pevg_score = sidecar_pevg
                .as_ref()
                .map(|p| p.score)
                .or_else(|| verdict_pevg.as_ref().map(|p| p.score))
                .unwrap_or(0.0);
            let verdict = match &result {
                CheckResult::Warn { .. } => Some(SimVerdict::Warn),
                CheckResult::Block { .. } => Some(SimVerdict::Block),
                CheckResult::Checkpoint { .. } => Some(SimVerdict::Checkpoint),
                _ => None,
            };
            if let Some(v) = verdict {
                let _ = self.tracer.record(TraceEvent::SimCheckRan {
                    sim_layer: check.layer_number(),
                    check_name: check.name().to_string(),
                    verdict: v,
                    evidence: result.message().map(str::to_string),
                    action_taken: result.action().and_then(|a| a.as_str()),
                    pevg_score: layer_pevg_score,
                    forward_signals: 0,
                    backward_signals: 0,
                });
            }
        }

        let total_duration_ms = start.elapsed().as_millis() as u64;
        let _ = self.tracer.record(TraceEvent::SimRunCompleted {
            layer_results: layer_trace,
            overall: overall.as_str().to_string(),
            total_duration_ms,
            budget_exceeded,
            context_modifications_count: modifications.len() as u32,
            pevg_score: verdict_pevg.as_ref().map(|p| p.score),
        });

        SimRunVerdict {
            layer_results: results,
            overall,
            context_modifications: modifications,
            total_duration_ms,
            budget_exceeded,
            pevg: verdict_pevg,
            attribution: verdict_attribution,
            loop_signal,
        }
    }
}

/// Map a `Warn` action to the assembly modification it requests.
/// `SavedCheckpoint`/`None` need no assembly change (the Checkpoint
/// outcome / a plain warning carry them).
fn map_action(action: &SIMAction) -> Option<ContextModification> {
    match action {
        SIMAction::InjectedPlanAnchor(text) => {
            Some(ContextModification::InjectPlanAnchor(text.clone()))
        }
        SIMAction::InjectedCorrectionHint(s) => {
            Some(ContextModification::InjectCorrectionHint(s.clone()))
        }
        SIMAction::ContextTrimmed(n) => Some(ContextModification::TrimHistory(*n as usize)),
        SIMAction::EscalateModelTier { to_tier, .. } => {
            Some(ContextModification::EscalateModelTier(*to_tier))
        }
        SIMAction::SavedCheckpoint | SIMAction::None => None,
    }
}
