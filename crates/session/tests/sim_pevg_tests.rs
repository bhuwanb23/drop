#![allow(clippy::unwrap_used, clippy::panic, clippy::expect_used)]
//! Sub-phase 4.2 tests (guide T1–T5, T11, FLAE T6–T10, runner
//! T12/T14): weighted PEVG formula/bands/streak/trending, FLAE
//! failure attribution, and the runner's sidecar wiring (verdict
//! fields, ctx rebind for layers 3–7, TUI `PevgUpdated` send).
//! T13 (TUI history) lives in agent-cli `tui/channels.rs` tests;
//! the loop-level LAYER_1 block test lives in `sim_loop_tests.rs`.

mod common;

use std::sync::mpsc;
use std::sync::{Arc, Mutex};

use agent_core::trace::{StateUpdate, Tracer};
use agent_core::types::SessionId;
use common::sim_support::{
    edit_result, mem_tracer, plain_row, run_tests_result, sim_check_row, tool_result, CaptureCheck,
    CtxFixture,
};
use serde_json::json;
use session::pha::sim::flae::AttributionCheck;
use session::pha::sim::pevg::{
    pevg_formula_weighted, BackwardSignal, ForwardSignal, PevgConfig, PevgEstimate, PevgState,
};
use session::pha::sim::signals::estimate;
use session::pha::sim::stub::StubCheck;
use session::pha::sim::types::{CheckOutcome, CheckResult, FailureLayer, SIMAction, SIMCheck};
use session::pha::sim::SIMRunner;

fn flae_outcome(fx: &CtxFixture) -> CheckOutcome {
    let ctx = fx.ctx();
    AttributionCheck::default().check_full(&ctx)
}

// ---------- T1: pure forward ----------

#[test]
fn t1_pure_forward_scores_healthy() {
    let mut fx = CtxFixture::new();
    fx.recent
        .push(edit_result(1, "src/auth/token.rs", true, "", "code"));
    fx.recent.push(run_tests_result(2, 0, 3));
    fx.recent.push(run_tests_result(3, 3, 0));
    fx.recent.push(plain_row("NODE_COMPLETION_DETECTED", 3));
    let ctx = fx.ctx();
    let pevg = estimate(&ctx, &PevgConfig::default());
    assert_eq!(
        pevg.forward_signals, 3,
        "edit + tests advanced + node complete"
    );
    assert!(
        pevg.forward_signal_weight >= 6.0,
        "weights: {}",
        pevg.forward_signal_weight
    );
    assert_eq!(pevg.backward_signals, 0);
    assert!((pevg.score - 1.0).abs() < 1e-6, "score {}", pevg.score);
    assert_eq!(pevg.state, PevgState::Healthy);
    assert_eq!(
        pevg.dominant_forward_signal,
        Some(ForwardSignal::TdgNodeMarkedComplete)
    );
    assert!(pevg.forward_this_turn);
}

// ---------- T2: pure regression ----------

#[test]
fn t2_pure_regression_scores_stalled() {
    let mut fx = CtxFixture::new();
    fx.recent.push(tool_result("run_command", 1, true));
    fx.recent.push(tool_result("run_command", 2, false));
    fx.recent.push(sim_check_row("MLLD", "BLOCK", 3));
    let ctx = fx.ctx();
    let pevg = estimate(&ctx, &PevgConfig::default());
    assert_eq!(pevg.forward_signal_weight, 0.0);
    assert_eq!(pevg.backward_signals, 2, "compile error + sim block");
    assert_eq!(
        pevg.dominant_backward_signal.map(|s| s.weight()),
        Some(BackwardSignal::CompileErrorIntroduced.weight())
    );
    assert_eq!(pevg.score, 0.0);
    assert_eq!(pevg.state, PevgState::Stalled);
}

// ---------- T3: budget-drag formula ----------

#[test]
fn t3_budget_drag_formula() {
    // Direct: F=2, B=0, C=28000/35000=0.8, T=4 → 2/(0.8*4*0.5+1) ≈ 0.769.
    let direct = pevg_formula_weighted(2.0, 0.0, 28_000.0 / 35_000.0, 4);
    assert!((direct - 0.769).abs() < 0.001, "direct {direct}");

    // Engine-level: same drag with F=2 from a test-count advance.
    let mut fx = CtxFixture::new();
    fx.budget.tokens_used = 28_000;
    fx.budget.task_budget = 35_000;
    fx.streak = 4;
    fx.recent.push(run_tests_result(2, 0, 1));
    fx.recent.push(run_tests_result(3, 2, 0));
    let ctx = fx.ctx();
    let pevg = estimate(&ctx, &PevgConfig::default());
    assert_eq!(pevg.forward_signal_weight, 2.0);
    assert!((pevg.budget_consumption_ratio - 0.8).abs() < 1e-6);
    assert!((pevg.score - 0.769).abs() < 0.001, "engine {}", pevg.score);
    assert_eq!(pevg.state, PevgState::Healthy);
}

// ---------- T4: streak passthrough + forward flag ----------

#[test]
fn t4_streak_and_forward_flag() {
    // Latest turn has no forward signal → loop would increment.
    let mut fx = CtxFixture::new();
    fx.streak = 2;
    fx.recent.push(edit_result(1, "src/lib.rs", true, "a", "b"));
    fx.recent.push(tool_result("run_command", 3, true));
    let ctx = fx.ctx();
    let pevg = estimate(&ctx, &PevgConfig::default());
    assert_eq!(pevg.consecutive_no_progress_turns, 2);
    assert!(!pevg.forward_this_turn);

    // Latest turn edited → forward flag set (loop resets streak).
    let mut fx = CtxFixture::new();
    fx.streak = 5;
    fx.recent.push(edit_result(3, "src/lib.rs", true, "a", "b"));
    let ctx = fx.ctx();
    let pevg = estimate(&ctx, &PevgConfig::default());
    assert!(pevg.forward_this_turn);
}

// ---------- T5: state band boundaries ----------

#[test]
fn t5_state_band_boundaries() {
    let cfg = PevgConfig::default();
    assert_eq!(cfg.state_for(0.70), PevgState::Healthy);
    assert_eq!(cfg.state_for(0.699), PevgState::Nominal);
    assert_eq!(cfg.state_for(0.45), PevgState::Nominal);
    assert_eq!(cfg.state_for(0.449), PevgState::Degraded);
    assert_eq!(cfg.state_for(0.20), PevgState::Degraded);
    assert_eq!(cfg.state_for(0.199), PevgState::Stalled);
    assert_eq!(cfg.state_for(0.0), PevgState::Stalled);
}

// ---------- T11: trending flags ----------

#[test]
fn t11_trending_flags() {
    let mut fx = CtxFixture::new();
    fx.last_pevg = Some(PevgEstimate::restored(0.5, PevgState::Nominal));
    fx.recent.push(edit_result(3, "src/lib.rs", true, "a", "b"));
    let ctx = fx.ctx();
    let pevg = estimate(&ctx, &PevgConfig::default());
    assert!(pevg.score > 0.5);
    assert!(pevg.is_trending_up);
    assert!(!pevg.is_trending_down);

    let mut fx = CtxFixture::new();
    fx.last_pevg = Some(PevgEstimate::restored(0.9, PevgState::Healthy));
    let ctx = fx.ctx();
    let pevg = estimate(&ctx, &PevgConfig::default());
    assert_eq!(pevg.score, 0.0);
    assert!(!pevg.is_trending_up);
    assert!(pevg.is_trending_down);
}

// ---------- T6: FLAE LAYER_4 (environment) ----------

#[test]
fn t6_flae_layer4_env_pattern() {
    let mut fx = CtxFixture::new();
    let mut row = tool_result("run_command", 3, false);
    row.output = Some("bash: cargo: command not found".to_string());
    fx.recent.push(row);
    let outcome = flae_outcome(&fx);
    assert_eq!(outcome.attribution, Some(FailureLayer::Layer4));
    assert!(outcome.pevg.is_some());
    match &outcome.result {
        CheckResult::Warn {
            message,
            action_taken,
        } => {
            assert!(message.contains("LAYER_4"), "{message}");
            assert!(matches!(action_taken, SIMAction::InjectedCorrectionHint(_)));
        }
        other => panic!("expected Warn, got {other:?}"),
    }
}

// ---------- T7: FLAE LAYER_3 (wrong file) ----------

#[test]
fn t7_flae_layer3_wrong_file() {
    let mut fx = CtxFixture::new();
    fx.with_node("src/lib.rs", "crate::alpha");
    fx.tool_calls.push((
        "edit_file".to_string(),
        json!({"path": "src/other.rs", "old_text": "a", "new_text": "b"}),
        false,
    ));
    fx.recent
        .push(edit_result(3, "src/other.rs", false, "a", "b"));
    let outcome = flae_outcome(&fx);
    assert_eq!(outcome.attribution, Some(FailureLayer::Layer3));
    match &outcome.result {
        CheckResult::Warn {
            message,
            action_taken,
        } => {
            assert!(
                message.contains("edit target does not match current node"),
                "{message}"
            );
            assert_eq!(*action_taken, SIMAction::None);
        }
        other => panic!("expected Warn, got {other:?}"),
    }
}

// ---------- T8: FLAE LAYER_1 (specification, adapted) ----------

#[test]
fn t8_flae_layer1_block() {
    let mut fx = CtxFixture::new();
    fx.streak = 3;
    fx.recent.push(run_tests_result(1, 0, 1));
    fx.recent.push(run_tests_result(2, 0, 1));
    fx.recent.push(run_tests_result(3, 0, 1));
    let outcome = flae_outcome(&fx);
    assert_eq!(outcome.attribution, Some(FailureLayer::Layer1));
    match &outcome.result {
        CheckResult::Block {
            reason,
            instruction,
        } => {
            assert!(reason.contains("LAYER_1 specification failure"), "{reason}");
            assert!(instruction.is_some());
        }
        other => panic!("expected Block, got {other:?}"),
    }
}

// ---------- T9: FLAE LAYER_2 default (4.4: retry rule) ----------

#[test]
fn t9_flae_layer2_default_escalates() {
    let mut fx = CtxFixture::new();
    fx.recent.push(run_tests_result(3, 1, 1));
    let outcome = flae_outcome(&fx);
    // Default fixture tier = 2 with full retry budget → escalate.
    match &outcome.result {
        CheckResult::Warn {
            message,
            action_taken: SIMAction::EscalateModelTier { from_tier, to_tier },
        } => {
            assert_eq!(*from_tier, 2);
            assert_eq!(*to_tier, 3);
            assert!(message.contains("LAYER_2 capability failure"), "{message}");
        }
        other => panic!("expected escalation Warn, got {other:?}"),
    }
    assert_eq!(outcome.attribution, Some(FailureLayer::Layer2));
    assert!(outcome.pevg.is_some());
}

// ---------- T10: clean turn ----------

#[test]
fn t10_flae_clean_turn_pass_no_attribution() {
    let mut fx = CtxFixture::new();
    fx.recent.push(edit_result(3, "src/lib.rs", true, "a", "b"));
    fx.recent.push(run_tests_result(3, 2, 0));
    let outcome = flae_outcome(&fx);
    assert_eq!(outcome.result, CheckResult::Pass);
    assert_eq!(outcome.attribution, None);
    let pevg = outcome.pevg.expect("pevg attached on clean turns");
    assert!(pevg.forward_this_turn);
}

// ---------- T12: runner verdict + TUI send ----------

#[test]
fn t12_runner_verdict_pevg_and_tui_send() {
    let (state_tx, state_rx) = mpsc::channel();
    let tracer = Arc::new(Tracer::in_memory(SessionId::new(), None, Some(state_tx)).unwrap());
    let runner = SIMRunner::with_stubs(
        tracer,
        100,
        3,
        PevgConfig::default(),
        session::pha::sim::TeccsConfig::default(),
        session::pha::sim::RetryPolicy::default(),
        session::pha::sim::PlanAnchorConfig::default(),
        session::pha::sim::MlldConfig::default(),
        session::pha::sim::PreflightConfig::default(),
    );
    let mut fx = CtxFixture::new();
    fx.recent.push(edit_result(3, "src/lib.rs", true, "a", "b"));
    let ctx = fx.ctx();
    let verdict = runner.run(&ctx);
    let pevg = verdict.pevg.expect("verdict carries pevg");
    assert!((0.0..=1.0).contains(&pevg.score), "score {}", pevg.score);
    assert_eq!(verdict.attribution, None);

    let mut sent = None;
    while let Ok(update) = state_rx.try_recv() {
        if let StateUpdate::PevgUpdated(score) = update {
            sent = Some(score);
        }
    }
    assert_eq!(sent, Some(pevg.score), "tracer state sink got PevgUpdated");
}

// ---------- T14: ctx rebind for layers 3-7 ----------

#[test]
fn t14_runner_rebinds_pevg_for_layer3() {
    let seen = Arc::new(Mutex::new(None));
    let mut checks = StubCheck::seven();
    checks[1] = Box::new(AttributionCheck::default());
    checks[2] = Box::new(CaptureCheck::new(3, Arc::clone(&seen)));
    let runner = SIMRunner::with_checks(
        checks,
        mem_tracer(None),
        100,
        3,
        PevgConfig::default(),
        session::pha::sim::TeccsConfig::default(),
        session::pha::sim::RetryPolicy::default(),
        session::pha::sim::PlanAnchorConfig::default(),
        session::pha::sim::MlldConfig::default(),
        session::pha::sim::PreflightConfig::default(),
    )
    .unwrap();
    let mut fx = CtxFixture::new();
    fx.recent.push(edit_result(3, "src/lib.rs", true, "a", "b"));
    let ctx = fx.ctx();
    let verdict = runner.run(&ctx);

    let captured = seen.lock().unwrap().expect("capture check ran");
    assert_eq!(
        captured,
        verdict.pevg.as_ref().map(|p| p.score),
        "layer 3 saw layer 2's estimate in the rebound ctx"
    );
    assert!(captured.is_some());
}
