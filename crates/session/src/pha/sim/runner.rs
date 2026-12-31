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
//! one per-layer `SimCheckRan` for every non-Pass, non-Skipped layer
//! (PEVG stays 0.0 until 4.2; emitting Pass layers would zero the TUI
//! PEVG meter on every clean turn). TUI/CI log lines are produced by
//! the tracer's `format_log` from these events.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;
use std::time::Instant;

use agent_core::trace::event::{SimLayerTrace, SimVerdict, TraceEvent};
use agent_core::trace::Tracer;

use super::stub::StubCheck;
use super::types::{
    CheckResult, ContextModification, SIMAction, SIMCheck, SIMContext, SimOutcome, SimRunVerdict,
    SkipReason,
};

pub struct SIMRunner {
    tracer: Arc<Tracer>,
    checks: Vec<Box<dyn SIMCheck>>,
    budget_ms: u32,
    checkpoint_interval: u8,
    last_checkpoint_turn: AtomicU32,
}

impl SIMRunner {
    /// Runner with the seven Pass stubs (behavior-neutral; 4.1 default).
    pub fn with_stubs(tracer: Arc<Tracer>, budget_ms: u32, checkpoint_interval: u8) -> Self {
        Self {
            tracer,
            checks: StubCheck::seven(),
            budget_ms,
            checkpoint_interval,
            last_checkpoint_turn: AtomicU32::new(0),
        }
    }

    /// Runner over caller-supplied checks. Validates exactly 7 layers in
    /// ascending `layer_number` order 1..=7.
    pub fn with_checks(
        checks: Vec<Box<dyn SIMCheck>>,
        tracer: Arc<Tracer>,
        budget_ms: u32,
        checkpoint_interval: u8,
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
            last_checkpoint_turn: AtomicU32::new(0),
        })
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

        for (i, check) in self.checks.iter().enumerate() {
            let (result, duration_ms) = if blocked {
                (
                    CheckResult::Skipped {
                        reason: SkipReason::HardShortCircuit,
                    },
                    0,
                )
            } else if start.elapsed().as_micros() as u64 >= budget_us {
                budget_exceeded = true;
                (
                    CheckResult::Skipped {
                        reason: SkipReason::BudgetExceeded,
                    },
                    0,
                )
            } else if !check.is_applicable(ctx) {
                (
                    CheckResult::Skipped {
                        reason: SkipReason::NotApplicable,
                    },
                    0,
                )
            } else {
                let t = Instant::now();
                let r = check.check(ctx);
                (r, t.elapsed().as_millis() as u64)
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
                CheckResult::Checkpoint { .. } => {
                    if overall != SimOutcome::BlockThisTurn {
                        overall = SimOutcome::Checkpoint;
                    }
                }
                _ => {}
            }

            layer_trace.push(SimLayerTrace {
                layer: check.layer_number(),
                name: check.name().to_string(),
                verdict: result.verdict_str().to_string(),
                message: result.message().map(str::to_string),
                action_taken: result.action().and_then(|a| a.as_str()),
                duration_ms,
            });
            if i < 7 {
                results[i] = result.clone();
            }

            // Per-layer trace + TUI entry for executed non-Pass layers.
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
                    pevg_score: 0.0,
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
            pevg_score: None,
        });

        SimRunVerdict {
            layer_results: results,
            overall,
            context_modifications: modifications,
            total_duration_ms,
            budget_exceeded,
        }
    }
}

/// Map a `Warn` action to the assembly modification it requests.
/// `SavedCheckpoint`/`None` need no assembly change (the Checkpoint
/// outcome / a plain warning carry them).
fn map_action(action: &SIMAction) -> Option<ContextModification> {
    match action {
        SIMAction::InjectedPlanAnchor => Some(ContextModification::InjectPlanAnchor),
        SIMAction::InjectedCorrectionHint(s) => {
            Some(ContextModification::InjectCorrectionHint(s.clone()))
        }
        SIMAction::ContextTrimmed(n) => Some(ContextModification::TrimHistory(*n as usize)),
        SIMAction::SavedCheckpoint | SIMAction::None => None,
    }
}
