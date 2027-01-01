#![allow(clippy::unwrap_used, clippy::panic, clippy::expect_used)]
//! Sub-phase 4.5 Plan Anchor tests (guide T1–T17 adapted): the five
//! drift classes, severity modulation (LAYER_3 / STALLED upgrades),
//! false-positive suppression, drift-history escalation (trim at 3,
//! Block at 5+ HIGH), anchor budget, and loop-level injection/trim.
//! Guide T18 (induced-drift live run) is the gates live smoke.

mod common;

use agent_core::types::{NodeId, TestRunResult};
use common::orient_harness::{
    node_json, orient_text, plan_tail, setup_execute, structured_action, text_action, tool_action,
};
use common::sim_support::{drain_logs, edit_result, mem_tracer, tool_result, CtxFixture};
use common::tool_fixture::INDEXED_FILES;
use common::MockAction;
use serde_json::{json, Value};
use session::ollama::llm::{ChatMessage, Role};
use session::pha::sim::anchor_text::{build_anchor, estimate_tokens, DriftClass};
use session::pha::sim::pevg::{PevgEstimate, PevgState};
use session::pha::sim::plan_anchor::{PlanAnchorCheck, PlanAnchorConfig};
use session::pha::sim::types::{CheckResult, FailureLayer, SIMAction, SIMCheck, SkipReason};
use session::pha::sim::SIMRunner;
use session::pha::LoopResult;
use std::sync::mpsc;

fn anchor_check() -> PlanAnchorCheck {
    PlanAnchorCheck::new(PlanAnchorConfig::default())
}

/// Two-node plan: node 0 = auth token (current), node 1 = api
/// middleware (no edge between them unless a test adds one).
fn two_node_fx() -> CtxFixture {
    let mut fx = CtxFixture::new();
    fx.with_node("src/auth/token.rs", "auth::token::validate");
    fx.with_node("src/api/middleware.rs", "api::middleware::guard");
    fx.full.nodes[0].covering_tests = vec![
        "auth::tests::test_validate_expiry".to_string(),
        "auth::tests::test_validate_refresh".to_string(),
    ];
    fx.full.nodes[0].change_description =
        "Fix JWT expiry to use UTC timestamps in validate".to_string();
    fx
}

fn get_entity_row(
    turn: u32,
    name: &str,
    include_body: bool,
) -> session::pha::sim::types::TraceRecent {
    let mut row = tool_result("get_entity", turn, true);
    row.tool_input = Some(json!({"name": name, "include_body": include_body}).to_string());
    row
}

fn run_tests_row(turn: u32, targets: &[&str]) -> session::pha::sim::types::TraceRecent {
    let mut row = tool_result("run_tests", turn, true);
    row.tool_input = Some(json!({"targets": targets}).to_string());
    row
}

fn with_pass(fx: &mut CtxFixture, node: NodeId, pass: u32, fail: u32) {
    fx.test_results.insert(
        node,
        TestRunResult {
            targets: vec!["auth::tests::test_validate_expiry".to_string()],
            pass_count: pass,
            fail_count: fail,
            skip_count: 0,
            results: Vec::new(),
            captured_turn: 0,
        },
    );
}

fn warn_parts(result: &CheckResult) -> (&str, &SIMAction) {
    match result {
        CheckResult::Warn {
            message,
            action_taken,
        } => (message.as_str(), action_taken),
        other => panic!("expected Warn, got {other:?}"),
    }
}

// ---------- T1: Class 1 wrong entity ----------

#[test]
fn t1_class1_wrong_entity_high_anchor() {
    let mut fx = two_node_fx();
    fx.recent
        .push(edit_result(3, "src/api/middleware.rs", true, "a", "b"));
    let ctx = fx.ctx();
    let result = anchor_check().check(&ctx);
    let (message, action) = warn_parts(&result);
    assert!(message.contains("wrong entity edited"), "{message}");
    assert!(message.contains("severity HIGH"), "{message}");
    assert!(message.contains("1 consecutive turn(s)"), "{message}");
    match action {
        SIMAction::InjectedPlanAnchor(text) => {
            assert!(text.contains("CURRENT POSITION [plan anchor]:"), "{text}");
            assert!(text.contains("src/auth/token.rs"), "{text}");
            assert!(
                text.contains("Return to editing auth::token::validate in src/auth/token.rs"),
                "{text}"
            );
        }
        other => panic!("expected InjectedPlanAnchor, got {other:?}"),
    }
}

// ---------- T2: FP suppressor — natural advance ----------

#[test]
fn t2_fp_natural_advance_soft_hint_only() {
    let mut fx = two_node_fx();
    with_pass(&mut fx, NodeId(0), 2, 0);
    fx.recent
        .push(edit_result(3, "src/api/middleware.rs", true, "a", "b"));
    let ctx = fx.ctx();
    let result = anchor_check().check(&ctx);
    let (message, action) = warn_parts(&result);
    assert!(message.contains("severity LOW"), "{message}");
    match action {
        SIMAction::InjectedCorrectionHint(text) => {
            assert!(text.contains("CURRENT POSITION [plan anchor]:"), "{text}");
            assert!(!text.contains("Return to editing"), "{text}");
        }
        other => panic!("expected soft hint, got {other:?}"),
    }
}

// ---------- T3: Class 2 scope expansion ----------

#[test]
fn t3_class2_scope_expansion_critical() {
    let mut fx = two_node_fx();
    fx.recent
        .push(edit_result(3, "src/other.rs", true, "a", "b"));
    let ctx = fx.ctx();
    let result = anchor_check().check(&ctx);
    let (message, action) = warn_parts(&result);
    assert!(message.contains("scope expansion"), "{message}");
    assert!(message.contains("severity CRITICAL"), "{message}");
    match action {
        SIMAction::InjectedPlanAnchor(text) => {
            assert!(
                text.contains("AUTHORIZED FILES (only these may be edited):"),
                "{text}"
            );
            assert!(text.contains("src/auth/token.rs"), "{text}");
            assert!(text.contains("src/api/middleware.rs"), "{text}");
            assert!(
                text.contains("Do not edit src/other.rs — it is not in the plan"),
                "{text}"
            );
        }
        other => panic!("expected InjectedPlanAnchor, got {other:?}"),
    }
}

// ---------- T4: Class 3 test confusion ----------

#[test]
fn t4_class3_test_confusion_medium() {
    let mut fx = two_node_fx();
    fx.recent
        .push(run_tests_row(3, &["api::tests::test_rate_limit"]));
    let ctx = fx.ctx();
    let result = anchor_check().check(&ctx);
    let (message, action) = warn_parts(&result);
    assert!(message.contains("covering test confusion"), "{message}");
    assert!(message.contains("severity MEDIUM"), "{message}");
    match action {
        SIMAction::InjectedPlanAnchor(text) => {
            assert!(text.contains("auth::tests::test_validate_expiry"), "{text}");
            assert!(
                text.contains(
                    "Run only the covering tests listed above, not api::tests::test_rate_limit"
                ),
                "{text}"
            );
        }
        other => panic!("expected InjectedPlanAnchor, got {other:?}"),
    }
}

// ---------- T5: Class 4 completed revisit ----------

#[test]
fn t5_class4_completed_revisit() {
    let mut fx = two_node_fx();
    fx.completed.insert(NodeId(0));
    fx.recent
        .push(edit_result(3, "src/auth/token.rs", true, "a", "b"));
    let mut ctx = fx.ctx();
    ctx.current_node_index = 1;
    let result = anchor_check().check(&ctx);
    let (message, action) = warn_parts(&result);
    assert!(message.contains("completed node revisit"), "{message}");
    match action {
        SIMAction::InjectedPlanAnchor(text) => {
            assert!(text.contains("COMPLETED (do not modify):"), "{text}");
            assert!(text.contains("✓ auth::token::validate"), "{text}");
            assert!(
                text.contains("Node 1 (auth::token::validate) is complete — work only on node 2"),
                "{text}"
            );
        }
        other => panic!("expected InjectedPlanAnchor, got {other:?}"),
    }

    // Secondary Class-4 signal: get_entity(include_body=true) on a
    // completed node's entity.
    let mut fx = two_node_fx();
    fx.completed.insert(NodeId(0));
    fx.recent
        .push(get_entity_row(3, "auth::token::validate", true));
    let mut ctx = fx.ctx();
    ctx.current_node_index = 1;
    let binding = anchor_check().check(&ctx);
    let (message, _) = warn_parts(&binding);
    assert!(message.contains("completed node revisit"), "{message}");
}

// ---------- T6: Class 5 response divergence ----------

#[test]
fn t6_class5_response_divergence() {
    let mut fx = two_node_fx();
    fx.last_response =
        Some("I think we should consider refactoring the entire module approach.".to_string());
    fx.last_pevg = Some(PevgEstimate::restored(0.3, PevgState::Degraded));
    let ctx = fx.ctx();
    let result = anchor_check().check(&ctx);
    let (message, action) = warn_parts(&result);
    assert!(message.contains("response divergence"), "{message}");
    assert!(message.contains("severity LOW"), "{message}");
    assert!(
        matches!(action, SIMAction::InjectedCorrectionHint(_)),
        "LOW divergence is hint-only: {action:?}"
    );

    // STALLED upgrades Class 5 to MEDIUM (full anchor).
    let mut fx = two_node_fx();
    fx.last_response =
        Some("I think we should consider refactoring the entire module approach.".to_string());
    fx.last_pevg = Some(PevgEstimate::restored(0.05, PevgState::Stalled));
    let ctx = fx.ctx();
    let result = anchor_check().check(&ctx);
    let (message, action) = warn_parts(&result);
    assert!(message.contains("severity MEDIUM"), "{message}");
    assert!(
        matches!(action, SIMAction::InjectedPlanAnchor(_)),
        "MEDIUM divergence anchors: {action:?}"
    );
}

// ---------- T7: LAYER_3 attribution upgrades severity ----------

#[test]
fn t7_layer3_attribution_upgrades_to_critical() {
    let mut fx = two_node_fx();
    fx.last_attribution = Some(FailureLayer::Layer3);
    fx.recent
        .push(edit_result(3, "src/api/middleware.rs", true, "a", "b"));
    let ctx = fx.ctx();
    let result = anchor_check().check(&ctx);
    let (message, _) = warn_parts(&result);
    assert!(message.contains("severity CRITICAL"), "{message}");
}

// ---------- T8/T14: drift counter via ctx snapshot ----------

#[test]
fn t8_effective_count_and_t14_reset_semantics() {
    let mut fx = two_node_fx();
    fx.drift_turns = 2;
    fx.recent
        .push(edit_result(3, "src/api/middleware.rs", true, "a", "b"));
    let ctx = fx.ctx();
    let result = anchor_check().check(&ctx);
    let (message, action) = warn_parts(&result);
    assert!(message.contains("3 consecutive turn(s)"), "{message}");
    assert!(matches!(action, SIMAction::InjectedPlanAnchor(_)));

    // Clean turn: Pass (the loop resets the persisted counter on
    // a layer-3 Pass; loop-level reset needs a following EXECUTE
    // turn — see t12 note).
    let mut fx = two_node_fx();
    fx.recent
        .push(edit_result(3, "src/auth/token.rs", true, "a", "b"));
    fx.last_response = Some("editing auth::token::validate in token.rs now".to_string());
    let ctx = fx.ctx();
    assert_eq!(anchor_check().check(&ctx), CheckResult::Pass);
}

// ---------- T9: 5+ consecutive HIGH drift -> Block ----------

#[test]
fn t9_fifth_turn_high_drift_blocks() {
    let mut fx = two_node_fx();
    fx.drift_turns = 4;
    fx.recent
        .push(edit_result(3, "src/api/middleware.rs", true, "a", "b"));
    let ctx = fx.ctx();
    match anchor_check().check(&ctx) {
        CheckResult::Block {
            reason,
            instruction: Some(instruction),
        } => {
            assert!(reason.contains("5 consecutive turns"), "{reason}");
            assert!(instruction.contains("Resetting context"), "{instruction}");
            assert!(
                instruction.contains("Start by calling: get_entity(\"auth::token::validate\""),
                "{instruction}"
            );
            assert!(instruction.contains("run_tests(targets="), "{instruction}");
        }
        other => panic!("expected Block, got {other:?}"),
    }
}

// ---------- T10: no drift -> Pass ----------

#[test]
fn t10_clean_turn_passes() {
    let mut fx = two_node_fx();
    fx.recent
        .push(edit_result(3, "src/auth/token.rs", true, "a", "b"));
    fx.recent
        .push(run_tests_row(3, &["auth::tests::test_validate_expiry"]));
    fx.last_response = Some("validate in src/auth/token.rs is fixed".to_string());
    let ctx = fx.ctx();
    assert_eq!(anchor_check().check(&ctx), CheckResult::Pass);
}

// ---------- T11: anchor token budget ----------

#[test]
fn t11_anchor_token_budget_and_truncation() {
    let fx = two_node_fx();
    let ctx = fx.ctx();
    let current = &fx.full.nodes[0];
    let minimal = build_anchor(&fx.full, current, 0, ctx.completed_node_ids, &[], None);
    assert!(
        estimate_tokens(&minimal) < 200,
        "minimal={} tok",
        estimate_tokens(&minimal)
    );

    let full = build_anchor(
        &fx.full,
        current,
        0,
        ctx.completed_node_ids,
        &[DriftClass::ScopeExpansion],
        Some("Do not edit src/other.rs — it is not in the plan."),
    );
    assert!(
        estimate_tokens(&full) < 400,
        "full={} tok",
        estimate_tokens(&full)
    );

    // Edge: many completed nodes blow past 400 -> truncate S2, keep S1.
    let mut big = CtxFixture::new();
    big.with_node("src/auth/token.rs", "auth::token::validate");
    for i in 1..40u32 {
        big.with_node(
            &format!("src/mod{i}/file.rs"),
            &format!("mod{i}::entity{i}"),
        );
        big.completed.insert(NodeId(i));
    }
    big.full.nodes[0].change_description = "x".repeat(400);
    let completed = big.completed.clone();
    let edge = build_anchor(
        &big.full,
        &big.full.nodes[0],
        0,
        &completed,
        &[DriftClass::CompletedRevisit, DriftClass::ScopeExpansion],
        Some("Node 2 is complete — work only on node 1."),
    );
    assert!(
        estimate_tokens(&edge) <= 400,
        "edge={} tok:\n{edge}",
        estimate_tokens(&edge)
    );
    assert!(edge.contains("CURRENT POSITION [plan anchor]:"), "{edge}");
    assert!(edge.contains("Node 2 is complete"), "{edge}");
}

// ---------- T16: not applicable before PLAN / empty plan ----------

#[test]
fn t16_not_applicable_without_plan_nodes() {
    let fx = CtxFixture::new();
    let ctx = fx.ctx();
    assert!(!anchor_check().is_applicable(&ctx));
    assert_eq!(
        anchor_check().check(&ctx),
        CheckResult::Skipped {
            reason: SkipReason::NotApplicable
        }
    );
}

// ---------- T17: TUI-visible SIM log entry (real pipeline) ----------

#[test]
fn t17_warn_renders_visible_sim_entry() {
    let mut fx = two_node_fx();
    fx.recent
        .push(edit_result(3, "src/api/middleware.rs", true, "a", "b"));
    let (tx, rx) = mpsc::channel();
    let runner = SIMRunner::with_stubs(
        mem_tracer(Some(tx)),
        100,
        3,
        session::pha::sim::pevg::PevgConfig::default(),
        session::pha::sim::TeccsConfig::default(),
        session::pha::sim::RetryPolicy::default(),
        PlanAnchorConfig::default(),
        session::pha::sim::MlldConfig::default(),
        session::pha::sim::PreflightConfig::default(),
    );
    let _ = runner.run(&fx.ctx());
    let entries = drain_logs(&rx);
    let warn = entries
        .iter()
        .find(|e| e.message.contains("PlanAnchor") && e.message.contains("WARN"))
        .expect("layer-3 Warn entry");
    assert!(
        format!("{:?}", warn.tag).contains("Sim"),
        "tag {:?}",
        warn.tag
    );
    assert!(!warn.verbose_only, "drift Warn visible in normal UI");
    assert!(
        warn.message
            .contains("plan drift detected — anchor injected"),
        "{}",
        warn.message
    );
    assert!(
        warn.message.contains("wrong entity edited"),
        "{}",
        warn.message
    );
}

// ---------- apply_trim unit semantics (guide T13 mechanics) ----------

fn msg(role: Role, content: &str) -> ChatMessage {
    ChatMessage {
        role,
        content: content.to_string(),
        tool_call_id: None,
        tool_calls: Vec::new(),
    }
}

#[test]
fn t13_apply_trim_keeps_first_and_last_turns() {
    use session::pha::sim::context::apply_trim;
    let mut history = Vec::new();
    for turn in 0..4 {
        history.push(msg(Role::Assistant, &format!("a{turn}")));
        history.push(msg(Role::Tool, &format!("t{turn}")));
        history.push(msg(Role::Assistant, &format!("x{turn}")));
    }
    // Room for one whole middle turn.
    let removed = apply_trim(&mut history, 3);
    assert_eq!(removed, 3);
    let contents: Vec<&str> = history.iter().map(|m| m.content.as_str()).collect();
    assert_eq!(
        contents,
        vec!["a0", "t0", "x0", "a2", "t2", "x2", "a3", "t3", "x3"]
    );

    // Long turns (5 msgs): a budget of 3 cuts at the first clean
    // round boundary inside the middle turn (after its tool result).
    let mut long_hist = Vec::new();
    for turn in 0..3 {
        long_hist.push(msg(Role::Assistant, &format!("a{turn}")));
        long_hist.push(msg(Role::Tool, &format!("t{turn}a")));
        long_hist.push(msg(Role::Assistant, &format!("b{turn}")));
        long_hist.push(msg(Role::Tool, &format!("t{turn}b")));
        long_hist.push(msg(Role::Assistant, &format!("x{turn}")));
    }
    let removed = apply_trim(&mut long_hist, 3);
    assert_eq!(removed, 2, "cut after first tool round of middle turn");
    let contents: Vec<&str> = long_hist.iter().map(|m| m.content.as_str()).collect();
    assert!(
        contents.starts_with(&["a0", "t0a", "b0", "t0b", "x0"]),
        "first turn intact: {contents:?}"
    );
    assert!(
        contents.ends_with(&["a2", "t2a", "b2", "t2b", "x2"]),
        "last turn intact: {contents:?}"
    );

    // Two-turn history: nothing removable.
    let mut short = vec![
        msg(Role::Assistant, "a0"),
        msg(Role::Tool, "t0"),
        msg(Role::Assistant, "x0"),
        msg(Role::Assistant, "a1"),
        msg(Role::Tool, "t1"),
        msg(Role::Assistant, "x1"),
    ];
    assert_eq!(apply_trim(&mut short, 10), 0);
    assert_eq!(short.len(), 6);
}

// ---------- Loop-level: T12 anchor in request + T15 correction ----------

fn plan_json(nodes: Vec<Value>, edges: Value, groups: Value, topo: Value) -> String {
    json!({
        "nodes": nodes,
        "edges": edges,
        "parallel_groups": groups,
        "topological_order": topo,
        "complexity": "Simple",
        "token_budget": 15000,
        "multi_agent_viable": false,
        "estimated_turns": 3
    })
    .to_string()
}

const ALPHA_OLD: &str = "pub fn alpha() -> i32 { 1 }";
const ALPHA_NEW: &str = "pub fn alpha() -> i32 {\n    // tuned behavior\n    1\n}";

fn edit_action(path: &str, old: &str, new: &str) -> MockAction {
    tool_action(
        "edit_file",
        json!({"path": path, "old_text": old, "new_text": new}),
    )
}

async fn base_actions(h: &common::orient_harness::Harness) -> Vec<MockAction> {
    let (alpha, alpha_test) = h.names("alpha");
    let plan = plan_json(
        vec![node_json(
            0,
            "alpha",
            &alpha,
            "src/lib.rs",
            "Tune alpha behavior for the requested change carefully now.",
            vec!["alpha_is_one".to_string()],
        )],
        json!([]),
        json!([[0]]),
        json!([0]),
    );
    vec![
        text_action(&orient_text(&[&alpha], &[&alpha_test], "Simple")),
        structured_action(&plan),
    ]
}

#[tokio::test]
async fn t12_loop_anchor_reaches_request_and_corrects() {
    // Turn 1 drifts to src/greet.rs (not in the plan); turn 2's
    // request must carry the anchor + separator; the model then
    // returns to alpha and completes (guide T15 shape).
    let mut h = setup_execute("sim45a", "fix the alpha helper", &INDEXED_FILES, 20, 3).await;
    let mut actions = base_actions(&h).await;
    actions.push(edit_action("src/greet.rs", "\"hello\"", "\"hi\""));
    actions.push(text_action("also tweaked greet"));
    actions.push(edit_action("src/lib.rs", ALPHA_OLD, ALPHA_NEW));
    actions.push(tool_action(
        "run_tests",
        json!({"targets": ["alpha_is_one"]}),
    ));
    actions.push(text_action("fixed now"));
    actions.push(tool_action(
        "task_complete",
        json!({"summary": "execute done"}),
    ));
    actions.extend(plan_tail());
    h.script(actions).await;
    let result = h.run().await;
    assert_eq!(result, LoopResult::TaskComplete);

    let bodies = h.bodies();
    assert!(
        bodies.contains("CURRENT POSITION [plan anchor]:"),
        "anchor reached request"
    );
    assert!(bodies.contains("━━━━━━━━━━━━━━━━━━━"), "separator present");
    assert!(
        bodies.contains("Do not edit src/greet.rs"),
        "scope directive present"
    );
    // The correcting turn completed the only node, so EXECUTE
    // exits before another SIM can classify it: the counter
    // persists at 1 (it resets on the next EXECUTE Pass — unit
    // T8 covers the Pass half). Blob mirrors state (resume-safe).
    assert_eq!(h.state.execute_state.drift_consecutive_turns, 1);
    let blob: String = h
        .conn
        .query_row(
            "SELECT state_value FROM session_state \
             WHERE state_key = 'execute_drift_consecutive_turns' \
             ORDER BY rowid DESC LIMIT 1",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(blob, "1");
    h.cleanup();
}

#[tokio::test]
async fn t13_loop_trim_after_three_drift_turns() {
    // Three consecutive scope-drift turns; at the 4th turn's SIM
    // the loop trims one whole middle turn and records
    // CONTEXT_TRIMMED, then the correct edit completes the node.
    let mut h = setup_execute("sim45b", "fix the alpha helper", &INDEXED_FILES, 25, 3).await;
    let mut actions = base_actions(&h).await;
    for i in 0..3 {
        actions.push(edit_action("src/greet.rs", "\"hello\"", "\"hi\""));
        actions.push(text_action(&format!("drift turn {i}")));
    }
    actions.push(edit_action("src/lib.rs", ALPHA_OLD, ALPHA_NEW));
    actions.push(tool_action(
        "run_tests",
        json!({"targets": ["alpha_is_one"]}),
    ));
    actions.push(text_action("fixed now"));
    actions.push(tool_action(
        "task_complete",
        json!({"summary": "execute done"}),
    ));
    actions.extend(plan_tail());
    h.script(actions).await;
    let result = h.run().await;
    assert_eq!(result, LoopResult::TaskComplete);

    let payload: String = h
        .conn
        .query_row(
            "SELECT payload FROM action_trace \
             WHERE action_type = 'CONTEXT_TRIMMED' \
             ORDER BY sequence_number DESC LIMIT 1",
            [],
            |r| r.get(0),
        )
        .expect("CONTEXT_TRIMMED row recorded");
    assert!(payload.contains("\"messages_removed\":3"), "{payload}");
    assert!(
        payload.contains("\"drift_consecutive_turns\":3"),
        "{payload}"
    );
    // Wholesale: single-node completion exits EXECUTE before a
    // resetting Pass SIM (see t12 note); counter persists at 3.
    assert_eq!(h.state.execute_state.drift_consecutive_turns, 3);
    h.cleanup();
}
