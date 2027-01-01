#![allow(clippy::unwrap_used, clippy::panic, clippy::expect_used)]
//! Sub-phase 4.1 SIM runner unit tests (guide T1–T9): pipeline
//! validation/order, all-pass proceed, timing headroom, Block hard
//! short-circuit, budget soft-skip, Warn modification mapping,
//! applicability gate, and Checkpoint continuation.

mod common;

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Instant;

use common::sim_support::{make_runner, mem_tracer, pass_specs, spec, CtxFixture, FakeCheck};
use session::pha::sim::stub::STUB_NAMES;
use session::pha::sim::types::{
    CheckResult, ContextModification, SIMAction, SIMCheck, SimOutcome, SkipReason,
};
use session::pha::sim::SIMRunner;

fn fake_box(layer: u8) -> Box<dyn SIMCheck> {
    Box::new(FakeCheck {
        layer,
        name: STUB_NAMES[(layer - 1) as usize].to_string(),
        result: CheckResult::Pass,
        applicable: true,
        calls: Arc::new(AtomicUsize::new(0)),
        sleep_ms: 0,
        once: false,
        fired: Arc::new(AtomicBool::new(false)),
    })
}

// ---------- T1: init / validation ----------

#[test]
fn sim_t1_init_validation() {
    let runner = SIMRunner::with_stubs(
        mem_tracer(None),
        100,
        3,
        session::pha::sim::pevg::PevgConfig::default(),
        session::pha::sim::TeccsConfig::default(),
        session::pha::sim::RetryPolicy::default(),
        session::pha::sim::PlanAnchorConfig::default(),
        session::pha::sim::MlldConfig::default(),
        session::pha::sim::PreflightConfig::default(),
    );
    assert_eq!(runner.budget_ms(), 100);
    assert_eq!(runner.checkpoint_interval(), 3);
    assert_eq!(runner.last_checkpoint_turn(), 0);
    runner.note_checkpoint(5);
    assert_eq!(runner.last_checkpoint_turn(), 5);

    let six: Vec<Box<dyn SIMCheck>> = (1..=6).map(fake_box).collect();
    assert!(SIMRunner::with_checks(
        six,
        mem_tracer(None),
        100,
        3,
        session::pha::sim::pevg::PevgConfig::default(),
        session::pha::sim::TeccsConfig::default(),
        session::pha::sim::RetryPolicy::default(),
        session::pha::sim::PlanAnchorConfig::default(),
        session::pha::sim::MlldConfig::default(),
        session::pha::sim::PreflightConfig::default()
    )
    .is_err());

    // Misordered layers (2 and 3 swapped) rejected.
    let misordered: Vec<Box<dyn SIMCheck>> = [1u8, 3, 2, 4, 5, 6, 7]
        .iter()
        .map(|&l| fake_box(l))
        .collect();
    assert!(SIMRunner::with_checks(
        misordered,
        mem_tracer(None),
        100,
        3,
        session::pha::sim::pevg::PevgConfig::default(),
        session::pha::sim::TeccsConfig::default(),
        session::pha::sim::RetryPolicy::default(),
        session::pha::sim::PlanAnchorConfig::default(),
        session::pha::sim::MlldConfig::default(),
        session::pha::sim::PreflightConfig::default()
    )
    .is_err());

    // Correctly ordered seven accepted.
    let seven: Vec<Box<dyn SIMCheck>> = (1..=7).map(fake_box).collect();
    assert!(SIMRunner::with_checks(
        seven,
        mem_tracer(None),
        100,
        3,
        session::pha::sim::pevg::PevgConfig::default(),
        session::pha::sim::TeccsConfig::default(),
        session::pha::sim::RetryPolicy::default(),
        session::pha::sim::PlanAnchorConfig::default(),
        session::pha::sim::MlldConfig::default(),
        session::pha::sim::PreflightConfig::default()
    )
    .is_ok());
}

// ---------- T2: all-pass ----------

#[test]
fn sim_t2_all_pass_proceeds() {
    let fx = CtxFixture::new();
    let runner = SIMRunner::with_stubs(
        mem_tracer(None),
        100,
        3,
        session::pha::sim::pevg::PevgConfig::default(),
        session::pha::sim::TeccsConfig::default(),
        session::pha::sim::RetryPolicy::default(),
        session::pha::sim::PlanAnchorConfig::default(),
        session::pha::sim::MlldConfig::default(),
        session::pha::sim::PreflightConfig::default(),
    );
    // last_checkpoint_turn == turn_number keeps TECCS inside its
    // cooldown (no interval trigger on the default fixture ctx).
    let mut ctx = fx.ctx();
    ctx.last_checkpoint_turn = 3;
    let verdict = runner.run(&ctx);
    assert_eq!(verdict.overall, SimOutcome::Proceed);
    assert!(verdict.context_modifications.is_empty());
    assert!(!verdict.budget_exceeded);
    // 4.5: the real Layer 3 is NotApplicable on the node-less
    // fixture; every other layer Passes.
    let passes_or_skipped_l3 = verdict.layer_results.iter().enumerate().all(|(i, r)| {
        *r == CheckResult::Pass
            || (i == 2
                && *r
                    == CheckResult::Skipped {
                        reason: SkipReason::NotApplicable,
                    })
    });
    assert!(passes_or_skipped_l3, "results: {:?}", verdict.layer_results);
}

// ---------- T3: timing ----------

#[test]
fn sim_t3_stub_runs_are_fast() {
    let fx = CtxFixture::new();
    let runner = SIMRunner::with_stubs(
        mem_tracer(None),
        100,
        3,
        session::pha::sim::pevg::PevgConfig::default(),
        session::pha::sim::TeccsConfig::default(),
        session::pha::sim::RetryPolicy::default(),
        session::pha::sim::PlanAnchorConfig::default(),
        session::pha::sim::MlldConfig::default(),
        session::pha::sim::PreflightConfig::default(),
    );
    let mut total = 0u64;
    let mut slowest = 0u64;
    for _ in 0..100 {
        let start = Instant::now();
        let verdict = runner.run(&fx.ctx());
        let wall = start.elapsed().as_millis() as u64;
        assert!(wall < 100, "single run took {wall}ms");
        slowest = slowest.max(verdict.total_duration_ms);
        total += wall;
    }
    assert!(slowest < 100, "slowest pipeline {slowest}ms");
    assert!(total / 100 < 10, "avg run {}ms", total / 100);
}

// ---------- T4: Block hard short-circuit ----------

#[test]
fn sim_t4_block_short_circuits() {
    let fx = CtxFixture::new();
    let mut specs = pass_specs();
    specs[3] = spec(CheckResult::Block {
        reason: "plan drift".to_string(),
        instruction: Some("re-read the plan".to_string()),
    });
    let (runner, calls) = make_runner(mem_tracer(None), 100, specs);
    let verdict = runner.run(&fx.ctx());
    assert_eq!(verdict.overall, SimOutcome::BlockThisTurn);
    assert_eq!(verdict.blocked_instruction(), Some("re-read the plan"));
    for (i, (counter, result)) in calls
        .iter()
        .zip(verdict.layer_results.iter())
        .skip(4)
        .enumerate()
    {
        assert_eq!(
            *result,
            CheckResult::Skipped {
                reason: SkipReason::HardShortCircuit
            },
            "layer {} skipped-hard",
            i + 5
        );
        assert_eq!(counter.load(Ordering::SeqCst), 0, "check {} not run", i + 5);
    }
    assert_eq!(calls[3].load(Ordering::SeqCst), 1);
}

// ---------- T5: budget soft-skip ----------

#[test]
fn sim_t5_budget_soft_skip() {
    let fx = CtxFixture::new();
    let mut specs = pass_specs();
    specs[0].sleep_ms = 3;
    let (runner, calls) = make_runner(mem_tracer(None), 1, specs);
    let verdict = runner.run(&fx.ctx());
    assert!(verdict.budget_exceeded);
    assert_eq!(verdict.overall, SimOutcome::Proceed);
    assert_eq!(
        verdict.layer_results[6],
        CheckResult::Skipped {
            reason: SkipReason::BudgetExceeded
        }
    );
    assert_eq!(calls[6].load(Ordering::SeqCst), 0, "last layer never ran");
}

// ---------- T6/T7: Warn mapping ----------

#[test]
fn sim_t6_warn_does_not_short_circuit() {
    let fx = CtxFixture::new();
    let mut specs = pass_specs();
    specs[2] = spec(CheckResult::Warn {
        message: "anchor stale".to_string(),
        action_taken: SIMAction::InjectedCorrectionHint("follow the anchor".to_string()),
    });
    let (runner, calls) = make_runner(mem_tracer(None), 100, specs);
    let verdict = runner.run(&fx.ctx());
    assert_eq!(verdict.overall, SimOutcome::ProceedWithModification);
    assert_eq!(
        verdict.context_modifications,
        vec![ContextModification::InjectCorrectionHint(
            "follow the anchor".to_string()
        )]
    );
    assert_eq!(calls[6].load(Ordering::SeqCst), 1, "later layers still ran");
}

#[test]
fn sim_t7_two_warns_two_modifications_in_order() {
    let fx = CtxFixture::new();
    let mut specs = pass_specs();
    specs[2] = spec(CheckResult::Warn {
        message: "anchor".to_string(),
        action_taken: SIMAction::InjectedPlanAnchor("anchor text".to_string()),
    });
    specs[5] = spec(CheckResult::Warn {
        message: "bloated".to_string(),
        action_taken: SIMAction::ContextTrimmed(2),
    });
    let (runner, _calls) = make_runner(mem_tracer(None), 100, specs);
    let verdict = runner.run(&fx.ctx());
    assert_eq!(
        verdict.context_modifications,
        vec![
            ContextModification::InjectPlanAnchor("anchor text".to_string()),
            ContextModification::TrimHistory(2),
        ]
    );
}

// ---------- T8: applicability gate ----------

#[test]
fn sim_t8_not_applicable_skips() {
    let fx = CtxFixture::new();
    let mut specs = pass_specs();
    specs[4].applicable = false;
    let (runner, calls) = make_runner(mem_tracer(None), 100, specs);
    let verdict = runner.run(&fx.ctx());
    assert_eq!(verdict.overall, SimOutcome::Proceed);
    assert_eq!(
        verdict.layer_results[4],
        CheckResult::Skipped {
            reason: SkipReason::NotApplicable
        }
    );
    assert_eq!(calls[4].load(Ordering::SeqCst), 0, "check() not invoked");
}

// ---------- T9: Checkpoint continues ----------

#[test]
fn sim_t9_checkpoint_continues_pipeline() {
    let fx = CtxFixture::new();
    let mut specs = pass_specs();
    specs[0] = spec(CheckResult::Checkpoint {
        description: "interval due".to_string(),
        trigger: session::pha::sim::CheckpointTrigger::IntervalReached {
            turns_since_last: 3,
        },
        frozen_solution_detected: false,
    });
    let (runner, calls) = make_runner(mem_tracer(None), 100, specs);
    let verdict = runner.run(&fx.ctx());
    assert_eq!(verdict.overall, SimOutcome::Checkpoint);
    assert!(calls.iter().all(|c| c.load(Ordering::SeqCst) == 1));
}
