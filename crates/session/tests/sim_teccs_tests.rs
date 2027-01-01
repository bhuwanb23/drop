#![allow(clippy::unwrap_used, clippy::panic, clippy::expect_used)]
//! Sub-phase 4.3 TECCS tests (guide T1–T11, T17, T18 adapted to
//! the loop-mediated design): trigger evaluation + cooldown,
//! frozen-solution detection, and previous-turn PEVG ordering.
//! T12–T14 (git helper) live in `sim_teccs_git_tests.rs`;
//! T15/T16 (trace payloads, full-session commit) live in
//! `sim_loop_tests.rs`.

mod common;

use agent_core::types::{NodeId, Phase, TestRunResult};
use common::sim_support::{mem_tracer, run_tests_result, CtxFixture};
use session::pha::sim::pevg::{PevgConfig, PevgEstimate, PevgState};
use session::pha::sim::teccs::{TECCSCheck, TeccsConfig};
use session::pha::sim::types::{
    CheckResult, CheckpointTrigger, ContextModification, FailureLayer, SIMAction, SIMCheck,
    SimOutcome,
};
use session::pha::sim::SIMRunner;

fn teccs() -> TECCSCheck {
    TECCSCheck::new(TeccsConfig::default())
}

fn node_fx() -> CtxFixture {
    let mut fx = CtxFixture::new();
    fx.with_node("src/lib.rs", "crate::alpha");
    fx
}

fn with_pass(fx: &mut CtxFixture, pass: u32, fail: u32) {
    fx.test_results.insert(
        NodeId(0),
        TestRunResult {
            targets: vec!["alpha_is_one".to_string()],
            pass_count: pass,
            fail_count: fail,
            skip_count: 0,
            results: Vec::new(),
            captured_turn: 0,
        },
    );
}

fn checkpoint_only(result: &CheckResult) -> (String, CheckpointTrigger, bool) {
    match result {
        CheckResult::Checkpoint {
            description,
            trigger,
            frozen_solution_detected,
        } => (
            description.clone(),
            trigger.clone(),
            *frozen_solution_detected,
        ),
        other => panic!("expected Checkpoint, got {other:?}"),
    }
}

// ---------- T1: PEVG spike fires ----------

#[test]
fn t1_pevg_spike_fires() {
    let mut fx = node_fx();
    fx.last_pevg = Some(PevgEstimate::restored(0.85, PevgState::Healthy));
    fx.second_pevg = Some(0.60);
    let ctx = fx.ctx();
    let (desc, trigger, frozen) = checkpoint_only(&teccs().check(&ctx));
    match trigger {
        CheckpointTrigger::PevgSpike { from, to } => {
            assert!((from - 0.60).abs() < 1e-6, "from={from}");
            assert!((to - 0.85).abs() < 1e-6, "to={to}");
        }
        other => panic!("expected PevgSpike, got {other:?}"),
    }
    assert!(desc.contains("0.60→0.85"), "{desc}");
    assert!(!frozen);
}

// ---------- T2: sub-threshold rise does not spike ----------

#[test]
fn t2_small_rise_no_spike() {
    let mut fx = node_fx();
    fx.last_pevg = Some(PevgEstimate::restored(0.83, PevgState::Healthy));
    fx.second_pevg = Some(0.70);
    let mut ctx = fx.ctx();
    ctx.turn_number = 4;
    ctx.last_checkpoint_turn = 2;
    assert_eq!(teccs().check(&ctx), CheckResult::Pass);
}

// ---------- T3: first all-tests-pass fires (overrides cooldown) ----------

#[test]
fn t3_first_all_tests_pass_fires() {
    let mut fx = node_fx();
    with_pass(&mut fx, 2, 0);
    let mut ctx = fx.ctx();
    ctx.turn_number = 3;
    ctx.last_checkpoint_turn = 3;
    let (desc, trigger, _) = checkpoint_only(&teccs().check(&ctx));
    match trigger {
        CheckpointTrigger::AllTestsPass {
            node_name,
            pass_count,
        } => {
            assert_eq!(node_name, "crate::alpha");
            assert_eq!(pass_count, 2);
        }
        other => panic!("expected AllTestsPass, got {other:?}"),
    }
    assert!(desc.contains("All covering tests pass"), "{desc}");
}

// ---------- T4: node already had all-pass → no Trigger 2 ----------

#[test]
fn t4_ever_passed_suppresses_trigger2() {
    let mut fx = node_fx();
    with_pass(&mut fx, 2, 0);
    fx.node_ever_passed = vec![true];
    let mut ctx = fx.ctx();
    ctx.turn_number = 4;
    ctx.last_checkpoint_turn = 2;
    assert_eq!(teccs().check(&ctx), CheckResult::Pass);
}

// ---------- T5/T6: interval trigger ----------

#[test]
fn t5_interval_fires_at_threshold() {
    let fx = node_fx();
    let mut ctx = fx.ctx();
    ctx.turn_number = 6;
    ctx.last_checkpoint_turn = 3;
    let (desc, trigger, _) = checkpoint_only(&teccs().check(&ctx));
    match trigger {
        CheckpointTrigger::IntervalReached { turns_since_last } => assert_eq!(turns_since_last, 3),
        other => panic!("expected IntervalReached, got {other:?}"),
    }
    assert!(desc.contains("Interval checkpoint (turn 6)"), "{desc}");
}

#[test]
fn t6_below_interval_passes() {
    let fx = node_fx();
    let mut ctx = fx.ctx();
    ctx.turn_number = 5;
    ctx.last_checkpoint_turn = 3;
    assert_eq!(teccs().check(&ctx), CheckResult::Pass);
}

// ---------- T7/T8: pre-risky triggers ----------

#[test]
fn t7_risk_keyword_fires() {
    let mut fx = node_fx();
    fx.last_response = Some("I'll need to refactor the module before continuing.".to_string());
    let mut ctx = fx.ctx();
    ctx.turn_number = 4;
    ctx.last_checkpoint_turn = 2;
    let (desc, trigger, _) = checkpoint_only(&teccs().check(&ctx));
    match trigger {
        CheckpointTrigger::PreRiskyAction { risk_description } => {
            assert!(risk_description.contains("refactor"), "{risk_description}");
        }
        other => panic!("expected PreRiskyAction, got {other:?}"),
    }
    assert!(desc.contains("Pre-risky-action checkpoint"), "{desc}");
    assert!(desc.contains("refactor"), "{desc}");
}

#[test]
fn t8_layer3_attribution_fires() {
    let mut fx = node_fx();
    fx.last_attribution = Some(FailureLayer::Layer3);
    let mut ctx = fx.ctx();
    ctx.turn_number = 4;
    ctx.last_checkpoint_turn = 2;
    let (desc, trigger, _) = checkpoint_only(&teccs().check(&ctx));
    match trigger {
        CheckpointTrigger::PreRiskyAction { risk_description } => {
            assert!(risk_description.contains("LAYER_3"), "{risk_description}");
        }
        other => panic!("expected PreRiskyAction, got {other:?}"),
    }
    assert!(desc.contains("LAYER_3"), "{desc}");
}

// ---------- T9: cooldown (min interval, Trigger 2 override) ----------

#[test]
fn t9_cooldown_suppresses_until_min_interval() {
    let cfg = TeccsConfig {
        interval_turns: 2,
        min_interval_turns: 2,
        high_pevg_threshold: 0.80,
    };
    let check = TECCSCheck::new(cfg);
    let fx = node_fx();

    let mut ctx = fx.ctx();
    ctx.turn_number = 5;
    ctx.last_checkpoint_turn = 3;
    assert!(matches!(
        check.check(&ctx),
        CheckResult::Checkpoint {
            trigger: CheckpointTrigger::IntervalReached { .. },
            ..
        }
    ));

    let mut ctx = fx.ctx();
    ctx.turn_number = 6;
    ctx.last_checkpoint_turn = 5;
    assert_eq!(check.check(&ctx), CheckResult::Pass);

    let mut ctx = fx.ctx();
    ctx.turn_number = 7;
    ctx.last_checkpoint_turn = 5;
    assert!(matches!(
        check.check(&ctx),
        CheckResult::Checkpoint {
            trigger: CheckpointTrigger::IntervalReached { .. },
            ..
        }
    ));

    // Trigger 2 overrides the cooldown even at zero turns since.
    let mut fx = node_fx();
    with_pass(&mut fx, 2, 0);
    let mut ctx = fx.ctx();
    ctx.turn_number = 5;
    ctx.last_checkpoint_turn = 5;
    assert!(matches!(
        check.check(&ctx),
        CheckResult::Checkpoint {
            trigger: CheckpointTrigger::AllTestsPass { .. },
            ..
        }
    ));
}

// ---------- T10/T11: frozen-solution detector ----------

fn frozen_fx() -> CtxFixture {
    let mut fx = node_fx();
    with_pass(&mut fx, 2, 0);
    fx.node_ever_passed = vec![true];
    fx.edited_files = vec!["src/lib.rs".to_string()];
    fx.turns_passing = 2;
    fx
}

#[test]
fn t10_frozen_only_warns_with_hint() {
    let fx = frozen_fx();
    let mut ctx = fx.ctx();
    ctx.turn_number = 4;
    ctx.last_checkpoint_turn = 2;
    match teccs().check(&ctx) {
        CheckResult::Warn {
            message,
            action_taken: SIMAction::InjectedCorrectionHint(hint),
        } => {
            assert!(message.contains("Frozen solution detected"), "{message}");
            assert!(hint.contains("task_complete"), "{hint}");
        }
        other => panic!("expected frozen Warn, got {other:?}"),
    }
}

#[test]
fn t11_frozen_and_interval_checkpoints_with_hint_mod() {
    let fx = frozen_fx();
    let mut ctx = fx.ctx();
    ctx.turn_number = 6;
    ctx.last_checkpoint_turn = 3;

    let (_, trigger, frozen) = checkpoint_only(&teccs().check(&ctx));
    assert!(frozen);
    assert!(matches!(trigger, CheckpointTrigger::IntervalReached { .. }));

    // Runner level: frozen checkpoint also yields the hint mod.
    let runner = SIMRunner::with_stubs(
        mem_tracer(None),
        100,
        3,
        PevgConfig::default(),
        TeccsConfig::default(),
        session::pha::sim::RetryPolicy::default(),
        session::pha::sim::PlanAnchorConfig::default(),
        session::pha::sim::MlldConfig::default(),
        session::pha::sim::PreflightConfig::default(),
    );
    let verdict = runner.run(&ctx);
    assert_eq!(verdict.overall, SimOutcome::Checkpoint);
    assert!(verdict.context_modifications.iter().any(|m| matches!(
        m,
        ContextModification::InjectCorrectionHint(h) if h.contains("task_complete")
    )));
}

// ---------- T17: Layer 1 reads previous turn's PEVG ----------

#[test]
fn t17_layer1_uses_previous_turn_pevg() {
    let mut fx = CtxFixture::new();
    fx.last_pevg = Some(PevgEstimate::restored(0.85, PevgState::Healthy));
    fx.second_pevg = Some(0.60);
    fx.recent.push(run_tests_result(3, 0, 2));
    let runner = SIMRunner::with_stubs(
        mem_tracer(None),
        100,
        3,
        PevgConfig::default(),
        TeccsConfig::default(),
        session::pha::sim::RetryPolicy::default(),
        session::pha::sim::PlanAnchorConfig::default(),
        session::pha::sim::MlldConfig::default(),
        session::pha::sim::PreflightConfig::default(),
    );
    let mut ctx = fx.ctx();
    ctx.turn_number = 5;
    ctx.last_checkpoint_turn = 3;
    let verdict = runner.run(&ctx);
    // Layer 1 spiked on the previous turn's 0.85…
    match &verdict.layer_results[0] {
        CheckResult::Checkpoint { description, .. } => {
            assert!(description.contains("0.60→0.85"), "{description}");
        }
        other => panic!("expected Layer 1 Checkpoint, got {other:?}"),
    }
    // …while Layer 2 computed this turn's (low) score afterwards.
    let pevg = verdict.pevg.expect("pevg attached");
    assert!(pevg.score < 0.5, "current-turn score {}", pevg.score);
}

// ---------- T18: is_applicable EXECUTE-only ----------

#[test]
fn t18_teccs_applicable_only_in_execute() {
    let fx = CtxFixture::new();
    let mut ctx = fx.ctx();
    ctx.current_phase = Phase::Orient;
    assert!(!TECCSCheck::default().is_applicable(&ctx));
    let ctx = fx.ctx();
    assert!(TECCSCheck::default().is_applicable(&ctx));
}
