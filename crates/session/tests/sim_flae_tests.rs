#![allow(clippy::unwrap_used, clippy::panic, clippy::expect_used)]
//! Sub-phase 4.4 FLAE tests (guide T1–T20 adapted): LAYER_4
//! extension (run_tests env scan + RFEE stage-6), LAYER_1
//! developer-message template, classification priority, the
//! model retry rule (eligibility/exhaustion), PEVG sidecar
//! presence, and the runner's same-run attribution rebind.
//! Basic L4/L3/L1/L2 classification lives in `sim_pevg_tests.rs`
//! (4.2 T6–T10); loop-level consumption (guide T13/T16/T17)
//! lives in `sim_loop_tests.rs`.

mod common;

use std::sync::{Arc, Mutex};

use agent_core::types::{BudgetState, NodeId, TestRunResult};
use common::sim_support::{edit_result, mem_tracer, run_tests_result, tool_result, CtxFixture};
use serde_json::json;
use session::pha::sim::flae::AttributionCheck;
use session::pha::sim::pevg::PevgConfig;
use session::pha::sim::retry::RetryPolicy;
use session::pha::sim::stub::StubCheck;
use session::pha::sim::teccs::TeccsConfig;
use session::pha::sim::types::{
    CheckOutcome, CheckResult, FailureLayer, SIMAction, SIMCheck, SIMContext,
};
use session::pha::sim::SIMRunner;

fn flae_outcome(fx: &CtxFixture) -> CheckOutcome {
    let ctx = fx.ctx();
    AttributionCheck::default().check_full(&ctx)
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

fn failing_fx() -> CtxFixture {
    let mut fx = CtxFixture::new();
    fx.recent.push(run_tests_result(3, 1, 1));
    fx
}

// ---------- T1: LAYER_4 via run_tests output ----------

#[test]
fn t1_layer4_run_tests_env_pattern() {
    let mut fx = CtxFixture::new();
    let mut row = tool_result("run_tests", 3, false);
    row.output = Some("error: command not found: validate_binary".to_string());
    fx.recent.push(row);
    let outcome = flae_outcome(&fx);
    assert_eq!(outcome.attribution, Some(FailureLayer::Layer4));
    match &outcome.result {
        CheckResult::Warn {
            message,
            action_taken: SIMAction::InjectedCorrectionHint(hint),
        } => {
            assert!(message.contains("LAYER_4 execution failure"), "{message}");
            assert!(message.contains("command not found"), "{message}");
            assert!(hint.contains("not installed"), "{hint}");
        }
        other => panic!("expected LAYER_4 Warn+hint, got {other:?}"),
    }
}

// ---------- T2: LAYER_4 via RFEE stage-6 edit failure ----------

#[test]
fn t2_layer4_stage6_edit_failure() {
    let mut fx = CtxFixture::new();
    let mut row = edit_result(3, "src/lib.rs", false, "old", "new");
    row.output = Some(
        json!({"success": false, "error": "old_text not found in 'src/lib.rs' (tried exact and fuzzy matching)"})
            .to_string(),
    );
    fx.recent.push(row);
    let outcome = flae_outcome(&fx);
    assert_eq!(outcome.attribution, Some(FailureLayer::Layer4));
    match &outcome.result {
        CheckResult::Warn {
            action_taken: SIMAction::InjectedCorrectionHint(hint),
            ..
        } => {
            assert!(hint.contains("read the current content"), "{hint}");
        }
        other => panic!("expected LAYER_4 Warn+hint, got {other:?}"),
    }
}

// ---------- T5: LAYER_1 developer message template ----------

#[test]
fn t5_layer1_developer_message_template() {
    let mut fx = CtxFixture::new();
    fx.with_node("src/lib.rs", "crate::alpha");
    with_pass(&mut fx, 0, 1);
    fx.streak = 3;
    fx.recent.push(run_tests_result(1, 0, 1));
    fx.recent.push(run_tests_result(2, 0, 1));
    fx.recent.push(run_tests_result(3, 0, 1));
    let outcome = flae_outcome(&fx);
    assert_eq!(outcome.attribution, Some(FailureLayer::Layer1));
    match &outcome.result {
        CheckResult::Block {
            reason,
            instruction: Some(text),
        } => {
            assert!(reason.contains("3 stuck turns"), "{reason}");
            assert!(
                text.contains("[AGENT] Task specification requires developer input."),
                "{text}"
            );
            assert!(text.contains("crate::alpha"), "{text}");
            assert!(text.contains("src/lib.rs"), "{text}");
            assert!(text.contains("3 consecutive turns"), "{text}");
            assert!(text.contains("alpha_is_one"), "{text}");
            assert!(text.contains("agent session resume"), "{text}");
        }
        other => panic!("expected LAYER_1 Block, got {other:?}"),
    }
}

// ---------- T6: LAYER_1 threshold not met → LAYER_2 ----------

#[test]
fn t6_layer1_below_threshold_is_layer2() {
    let mut fx = CtxFixture::new();
    fx.streak = 2;
    fx.recent.push(run_tests_result(1, 0, 1));
    fx.recent.push(run_tests_result(2, 0, 1));
    fx.recent.push(run_tests_result(3, 0, 1));
    let outcome = flae_outcome(&fx);
    assert_eq!(outcome.attribution, Some(FailureLayer::Layer2));
    assert!(matches!(outcome.result, CheckResult::Warn { .. }));
}

// ---------- T8: retry rule fires (tier 1 → 2) ----------

#[test]
fn t8_retry_escalates_tier1_to_tier2() {
    let mut fx = failing_fx();
    fx.current_tier = 1;
    let outcome = flae_outcome(&fx);
    assert_eq!(outcome.attribution, Some(FailureLayer::Layer2));
    match &outcome.result {
        CheckResult::Warn {
            message,
            action_taken: SIMAction::EscalateModelTier { from_tier, to_tier },
        } => {
            assert_eq!(*from_tier, 1);
            assert_eq!(*to_tier, 2);
            assert!(message.contains("escalating to Tier 2"), "{message}");
        }
        other => panic!("expected escalation Warn, got {other:?}"),
    }
}

// ---------- T9/T10/T11/T12: retry rule exhaustion ----------

#[test]
fn t9_retry_per_node_budget_exhausted() {
    let mut fx = failing_fx();
    fx.retry_this_node = 2;
    let outcome = flae_outcome(&fx);
    assert_eq!(outcome.attribution, Some(FailureLayer::Layer2));
    match &outcome.result {
        CheckResult::Warn {
            message,
            action_taken: SIMAction::None,
        } => {
            assert!(message.contains("escalation exhausted"), "{message}");
            assert!(message.contains("per-node"), "{message}");
        }
        other => panic!("expected exhausted Warn, got {other:?}"),
    }
}

#[test]
fn t10_retry_session_budget_exhausted() {
    let mut fx = failing_fx();
    fx.retry_this_session = 4;
    let outcome = flae_outcome(&fx);
    assert_eq!(outcome.attribution, Some(FailureLayer::Layer2));
    match &outcome.result {
        CheckResult::Warn {
            message,
            action_taken: SIMAction::None,
        } => {
            assert!(message.contains("escalation exhausted"), "{message}");
            assert!(message.contains("session"), "{message}");
        }
        other => panic!("expected exhausted Warn, got {other:?}"),
    }
}

#[test]
fn t11_retry_suppressed_under_budget_pressure() {
    let mut fx = failing_fx();
    fx.budget.current_state = BudgetState::Warning;
    let outcome = flae_outcome(&fx);
    assert_eq!(outcome.attribution, Some(FailureLayer::Layer2));
    match &outcome.result {
        CheckResult::Warn {
            message,
            action_taken: SIMAction::None,
        } => {
            assert!(message.contains("escalation exhausted"), "{message}");
            assert!(message.contains("budget pressure"), "{message}");
        }
        other => panic!("expected exhausted Warn, got {other:?}"),
    }
}

#[test]
fn t12_retry_at_max_tier_exhausted() {
    let mut fx = failing_fx();
    fx.current_tier = 3;
    let outcome = flae_outcome(&fx);
    assert_eq!(outcome.attribution, Some(FailureLayer::Layer2));
    match &outcome.result {
        CheckResult::Warn {
            message,
            action_taken: SIMAction::None,
        } => {
            assert!(message.contains("escalation exhausted"), "{message}");
            assert!(message.contains("maximum tier"), "{message}");
        }
        other => panic!("expected exhausted Warn, got {other:?}"),
    }
}

// ---------- T14: PEVG attached on every outcome ----------

#[test]
fn t14_pevg_attached_on_all_outcomes() {
    // Clean turn → Pass.
    let mut fx = CtxFixture::new();
    fx.recent.push(edit_result(3, "src/lib.rs", true, "a", "b"));
    fx.recent.push(run_tests_result(3, 2, 0));
    let outcome = flae_outcome(&fx);
    assert_eq!(outcome.result, CheckResult::Pass);
    let pevg = outcome.pevg.expect("pevg on Pass");
    assert!((0.0..=1.0).contains(&pevg.score));

    // LAYER_4.
    let mut fx = CtxFixture::new();
    let mut row = tool_result("run_command", 3, false);
    row.output = Some("bash: cargo: command not found".to_string());
    fx.recent.push(row);
    let outcome = flae_outcome(&fx);
    assert_eq!(outcome.attribution, Some(FailureLayer::Layer4));
    let pevg = outcome.pevg.expect("pevg on LAYER_4");
    assert!((0.0..=1.0).contains(&pevg.score));

    // LAYER_3 (wrong file).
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
    let pevg = outcome.pevg.expect("pevg on LAYER_3");
    assert!((0.0..=1.0).contains(&pevg.score));

    // LAYER_2 (escalation).
    let outcome = flae_outcome(&failing_fx());
    assert_eq!(outcome.attribution, Some(FailureLayer::Layer2));
    let pevg = outcome.pevg.expect("pevg on LAYER_2");
    assert!((0.0..=1.0).contains(&pevg.score));
}

// ---------- T20: LAYER_4 wins over LAYER_3 ----------

#[test]
fn t20_layer4_priority_over_layer3() {
    let mut fx = CtxFixture::new();
    fx.with_node("src/lib.rs", "crate::alpha");
    fx.tool_calls.push((
        "edit_file".to_string(),
        json!({"path": "src/other.rs", "old_text": "a", "new_text": "b"}),
        false,
    ));
    fx.recent
        .push(edit_result(3, "src/other.rs", false, "a", "b"));
    let mut row = tool_result("run_command", 3, false);
    row.output = Some("bash: cargo: command not found".to_string());
    fx.recent.push(row);
    let outcome = flae_outcome(&fx);
    assert_eq!(
        outcome.attribution,
        Some(FailureLayer::Layer4),
        "environment failure outranks context failure"
    );
}

// ---------- T15: same-run attribution rebind for Layer 3 ----------

struct CaptureAttrCheck {
    seen: Arc<Mutex<Option<FailureLayer>>>,
}

impl SIMCheck for CaptureAttrCheck {
    fn check(&self, ctx: &SIMContext<'_>) -> CheckResult {
        *self.seen.lock().unwrap() = ctx.last_attribution;
        CheckResult::Pass
    }

    fn layer_number(&self) -> u8 {
        3
    }

    fn name(&self) -> &str {
        "CaptureAttr"
    }
}

#[test]
fn t15_runner_rebinds_attribution_for_layer3() {
    let mut fx = CtxFixture::new();
    fx.with_node("src/lib.rs", "crate::alpha");
    fx.tool_calls.push((
        "edit_file".to_string(),
        json!({"path": "src/other.rs", "old_text": "a", "new_text": "b"}),
        false,
    ));
    fx.recent
        .push(edit_result(3, "src/other.rs", false, "a", "b"));

    let seen: Arc<Mutex<Option<FailureLayer>>> = Arc::new(Mutex::new(None));
    let checks: Vec<Box<dyn SIMCheck>> = vec![
        Box::new(StubCheck::new(1, "TECCS")),
        Box::new(AttributionCheck::default()),
        Box::new(CaptureAttrCheck {
            seen: Arc::clone(&seen),
        }),
        Box::new(StubCheck::new(4, "MLLD")),
        Box::new(StubCheck::new(5, "PreFlight")),
        Box::new(StubCheck::new(6, "GVP")),
        Box::new(StubCheck::new(7, "PEIM_MSRP")),
    ];
    let runner = SIMRunner::with_checks(
        checks,
        mem_tracer(None),
        100,
        3,
        PevgConfig::default(),
        TeccsConfig::default(),
        RetryPolicy::default(),
        session::pha::sim::PlanAnchorConfig::default(),
        session::pha::sim::MlldConfig::default(),
        session::pha::sim::PreflightConfig::default(),
    )
    .unwrap();
    let mut ctx = fx.ctx();
    ctx.last_checkpoint_turn = 3;
    let verdict = runner.run(&ctx);
    assert_eq!(verdict.attribution, Some(FailureLayer::Layer3));
    assert_eq!(
        *seen.lock().unwrap(),
        Some(FailureLayer::Layer3),
        "Layer 3 reads this turn's attribution via the rebind"
    );
}
