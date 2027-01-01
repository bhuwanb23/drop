#![allow(clippy::unwrap_used, clippy::panic, clippy::expect_used)]
//! Sub-phase 4.7 Pre-Flight tests (guide T1–T20 adapted): shadow
//! gate unit tests, rustfmt lint gate, tool-level file-unchanged
//! integration, retrospective Layer-5 check + loop drain, and a
//! harness completion run (broken edit blocked → corrected edit
//! applies → TaskComplete).

mod common;

use common::orient_harness::{
    node_json, orient_text, plan_tail, setup_execute, structured_action, text_action, tool_action,
};
use common::sim_support::CtxFixture;
use common::tool_fixture::{fixture, INDEXED_FILES};
use common::MockAction;
use serde_json::json;
use session::pha::sim::preflight::{PendingEdit, PreflightConfig, PreflightVerdict};
use session::pha::sim::preflight_check::PreFlightCheck;
use session::pha::sim::types::{CheckResult, PreflightRepeat, SIMAction, SIMCheck};
use session::pha::sim::PreflightGate;
use session::pha::LoopResult;
use session::toolcall::tools::real_registry;
use tools::Tool;

const CLEAN: &str = "pub fn f() -> i32 {\n    1\n}\n";

fn gate() -> PreflightGate {
    PreflightGate::new(PreflightConfig::default())
}

fn findings(verdict: &PreflightVerdict) -> Vec<&session::pha::sim::preflight::PreflightFinding> {
    match verdict {
        PreflightVerdict::Block { findings } | PreflightVerdict::Warn { findings } => {
            findings.iter().collect()
        }
        PreflightVerdict::Pass => Vec::new(),
    }
}

// ---------- Gate unit tests ----------

#[test]
fn t1_shadow_exact_clean_edit_passes() {
    // Exact-match shadow, clean syntax/type/lint → Pass, and
    // evaluate records nothing (the tool records Applied later).
    let g = gate();
    let v = g.evaluate(&PendingEdit::edit("src/lib.rs", CLEAN, "1", "2"));
    assert_eq!(v, PreflightVerdict::Pass);
    assert!(g.drain_records().is_empty());
    // Disabled gate short-circuits even a broken edit to Pass.
    let off = PreflightGate::new(PreflightConfig::disabled());
    let v = off.evaluate(&PendingEdit::edit("src/lib.rs", CLEAN, "    1\n}", "    2"));
    assert_eq!(v, PreflightVerdict::Pass);
}

#[test]
fn t2_not_found_blocks_before_gates() {
    let g = gate();
    let v = g.evaluate(&PendingEdit::edit("src/lib.rs", CLEAN, "absent text", "x"));
    assert!(v.is_block());
    assert_eq!(v.block_error_type(), "pre_flight_content_not_found");
    let records = g.drain_records();
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].error_type, "content_not_found");
}

#[test]
fn t3_clean_syntax_passes() {
    let v = gate().evaluate(&PendingEdit::edit("src/lib.rs", CLEAN, "1", "42"));
    assert_eq!(v, PreflightVerdict::Pass);
}

#[test]
fn t4_missing_brace_in_changed_lines_blocks() {
    let v = gate().evaluate(&PendingEdit::edit("src/lib.rs", CLEAN, "    1\n}", "    2"));
    assert!(v.is_block(), "verdict: {v:?}");
    assert_eq!(v.block_error_type(), "pre_flight_syntax");
    assert!(
        v.block_detail().contains("line"),
        "detail: {}",
        v.block_detail()
    );
    assert!(findings(&v).iter().any(|f| f.line.is_some()));
}

#[test]
fn t5_error_outside_changed_lines_passes() {
    // Pre-existing syntax error deep inside an untouched function
    // of a large Python file (lint skipped: no template) must not
    // block a clean edit elsewhere.
    let mut content = String::from("def f():\n    return 1\n");
    for i in 0..10 {
        content.push_str(&format!("\ndef g{i}():\n    return {i}\n"));
    }
    content.push_str("\ndef broken():\n    x = 1 +\n    return x\n");
    let v = gate().evaluate(&PendingEdit::edit(
        "mod.py", &content, "return 1", "return 2",
    ));
    assert_eq!(v, PreflightVerdict::Pass, "verdict: {v:?}");
}

#[test]
fn t10_return_bool_literal_consistent_passes() {
    let v = gate().evaluate(&PendingEdit::create(
        "src/lib.rs",
        "pub fn ready() -> bool {\n    true\n}\n",
        false,
    ));
    assert_eq!(v, PreflightVerdict::Pass, "verdict: {v:?}");
}

#[test]
fn t11_return_type_literal_mismatch_blocks() {
    let v = gate().evaluate(&PendingEdit::create(
        "src/lib.rs",
        "pub fn ready() -> bool {\n    1\n}\n",
        false,
    ));
    assert!(v.is_block(), "verdict: {v:?}");
    assert_eq!(v.block_error_type(), "pre_flight_type");
    assert!(findings(&v).iter().any(|f| f.code == "type_mismatch"));
    // Result-declared with a bool literal tail also mismatches.
    let v = gate().evaluate(&PendingEdit::create(
        "src/lib.rs",
        "pub fn load() -> Result<i32, ()> {\n    true\n}\n",
        false,
    ));
    assert!(
        v.is_block() && v.block_error_type() == "pre_flight_type",
        "{v:?}"
    );
}

#[test]
fn t11b_struct_literal_missing_field_blocks() {
    let content = "struct Point {\n    x: i32,\n    y: i32,\n}\n\n\
                   pub fn make() -> Point {\n    Point { x: 1 }\n}\n";
    let v = gate().evaluate(&PendingEdit::create("src/lib.rs", content, false));
    assert!(v.is_block(), "verdict: {v:?}");
    assert_eq!(v.block_error_type(), "pre_flight_type");
    assert!(v.block_detail().contains("missing required field"));
}

#[test]
fn t16_create_python_indentation_error_blocks() {
    let v = gate().evaluate(&PendingEdit::create("bad.py", "def f(:\n    pass\n", false));
    assert!(v.is_block(), "verdict: {v:?}");
    assert_eq!(v.block_error_type(), "pre_flight_syntax");
}

#[test]
fn t17_create_over_existing_blocks() {
    let v = gate().evaluate(&PendingEdit::create("src/lib.rs", CLEAN, true));
    assert!(v.is_block());
    assert_eq!(v.block_error_type(), "already_exists");
    assert_eq!(v.block_kind(), Some("already_exists"));
}

#[test]
fn t21_already_broken_file_edit_not_blocked() {
    // Current content has an error site; identity edit adds none
    // → not blocked (lint errors downgrade to warnings). A clean
    // file broken by the same shape of edit still blocks (T4).
    let v = gate().evaluate(&PendingEdit::edit("src/module0.rs", "a\n", "a", "b"));
    assert!(!v.is_block(), "verdict: {v:?}");
}

#[test]
fn t18_unknown_extension_passes_through() {
    let v = gate().evaluate(&PendingEdit::create("notes.xyz", "}{{{ not code", false));
    assert_eq!(v, PreflightVerdict::Pass);
}

// ---------- Lint gate tests ----------

#[test]
fn t6_rustfmt_clean_passes() {
    let v = gate().evaluate(&PendingEdit::create("src/lib.rs", CLEAN, false));
    assert_eq!(v, PreflightVerdict::Pass, "verdict: {v:?}");
}

#[test]
fn t7_rustfmt_parse_error_blocks_as_lint() {
    // Guide T7 used ruff codes; Rust v1 adapts to rustfmt parse
    // errors (broken tokens) surfacing as lint findings.
    let v = gate().evaluate(&PendingEdit::create(
        "src/lib.rs",
        "pub fn f( {\n    1\n}\n",
        false,
    ));
    assert!(v.is_block(), "verdict: {v:?}");
    assert!(
        findings(&v)
            .iter()
            .any(|f| f.gate == "lint" && f.code == "rustfmt_parse"),
        "findings: {v:?}"
    );
}

#[test]
fn t8_rustfmt_formatting_diff_warns_only() {
    let v = gate().evaluate(&PendingEdit::create(
        "src/lib.rs",
        "pub fn f() -> i32 {\n        1\n}\n",
        false,
    ));
    assert!(matches!(v, PreflightVerdict::Warn { .. }), "verdict: {v:?}");
    let warnings = v.warnings_json();
    assert_eq!(
        warnings.as_array().unwrap().len(),
        1,
        "warnings: {warnings}"
    );
    assert_eq!(warnings[0]["code"], "rustfmt");
}

#[test]
fn t9_lint_timeout_is_non_blocking_pass() {
    let cfg = PreflightConfig {
        lint_timeout_ms: 1,
        ..PreflightConfig::default()
    };
    let g = PreflightGate::new(cfg);
    let v = g.evaluate(&PendingEdit::edit("src/lib.rs", CLEAN, "1", "2"));
    assert_eq!(v, PreflightVerdict::Pass, "verdict: {v:?}");
}

#[test]
fn t15_lint_outcome_cached_by_shadow_hash() {
    let g = gate();
    let pending = PendingEdit::edit("src/lib.rs", CLEAN, "1", "2");
    let first = g.evaluate(&pending);
    assert_eq!(g.lint_cache_len(), 1);
    let second = g.evaluate(&pending);
    assert_eq!(first, second);
    assert_eq!(g.lint_cache_len(), 1);
}

#[test]
fn t19_temp_file_cleaned_up() {
    // Unique extension ⇒ unique temp-file suffix no other test
    // creates, so the count is deterministic under parallelism.
    let count = || {
        std::fs::read_dir(std::env::temp_dir())
            .unwrap()
            .filter(|e| {
                e.as_ref()
                    .unwrap()
                    .file_name()
                    .to_string_lossy()
                    .ends_with(".sim47t19")
            })
            .count()
    };
    let _ = gate().evaluate(&PendingEdit::create("src/t19.sim47t19", CLEAN, false));
    assert_eq!(count(), 0, "leaked temp files after evaluate");
}

// ---------- Tool integration ----------

fn tool(fx: &common::tool_fixture::Fixture, name: &str) -> std::sync::Arc<dyn Tool> {
    real_registry(fx.services.clone()).get(name).unwrap()
}

#[test]
fn t12_blocked_edit_never_touches_disk() {
    let fx = fixture("sim47t12", false, &INDEXED_FILES);
    let disk_path = fx.dir.join("src/lib.rs");
    let before = std::fs::read_to_string(&disk_path).unwrap();
    let output = tool(&fx, "edit_file")
        .execute(
            &json!({
                "path": "src/lib.rs",
                "old_text": "pub fn alpha() -> i32 { 1 }",
                "new_text": "pub fn alpha() -> i32 { 1",
            }),
            &fx.ctx,
        )
        .unwrap();
    let value = common::tool_fixture::content_json(&output);
    assert_eq!(value["status"], "error", "output: {value}");
    assert_eq!(value["error_type"], "pre_flight_syntax", "output: {value}");
    let after = std::fs::read_to_string(&disk_path).unwrap();
    assert_eq!(before, after, "blocked edit must not change disk bytes");
    let records = fx.services.preflight_gate.drain_records();
    assert_eq!(records.len(), 1);
    assert_eq!(
        records[0].outcome,
        session::pha::sim::preflight::PreflightOutcomeKind::Blocked
    );
    fx.cleanup();
}

// ---------- Retrospective Layer 5 (direct) ----------

#[test]
fn t14_layer5_pass_on_empty_repeat_warn_on_repeat() {
    let check = PreFlightCheck::new(PreflightConfig::default());
    assert_eq!(check.layer_number(), 5);
    assert_eq!(check.name(), "PreFlight");
    let fx = CtxFixture::new();
    assert!(check.is_applicable(&fx.ctx()));
    assert_eq!(check.check(&fx.ctx()), CheckResult::Pass);

    let mut fx = CtxFixture::new();
    fx.preflight_repeat = Some(PreflightRepeat {
        path: "src/lib.rs".to_string(),
        error_type: "syntax".to_string(),
        count: 3,
        detail: "syntax error at line 2".to_string(),
    });
    match check.check(&fx.ctx()) {
        CheckResult::Warn {
            message,
            action_taken,
        } => {
            assert!(message.contains("src/lib.rs"), "message: {message}");
            assert!(message.contains("3"), "message: {message}");
            match action_taken {
                SIMAction::InjectedCorrectionHint(hint) => {
                    assert!(hint.contains("get_file('src/lib.rs'"), "hint: {hint}");
                }
                other => panic!("expected correction hint, got {other:?}"),
            }
        }
        other => panic!("expected Warn, got {other:?}"),
    }
    // Disabled config: never applicable.
    let off = PreFlightCheck::new(PreflightConfig::disabled());
    let fx = CtxFixture::new();
    assert!(!off.is_applicable(&fx.ctx()));
}

// ---------- Harness integration (T13 retrospective + T20-lite) ----------

const ALPHA_OLD: &str = "pub fn alpha() -> i32 { 1 }";
const ALPHA_BROKEN: &str = "pub fn alpha() -> i32 { 1";
/// Distinct second broken attempt (identical repeats are deduped
/// by the round loop before dispatch).
const ALPHA_BROKEN_B: &str = "pub fn alpha() -> i32 {\n    1";
const ALPHA_NEW: &str = "pub fn alpha() -> i32 {\n    // tuned behavior\n    1\n}";

fn edit_action(path: &str, old: &str, new: &str) -> MockAction {
    tool_action(
        "edit_file",
        json!({"path": path, "old_text": old, "new_text": new}),
    )
}

async fn base_actions(h: &common::orient_harness::Harness) -> Vec<MockAction> {
    let (alpha, alpha_test) = h.names("alpha");
    let plan = json!({
        "nodes": [node_json(
            0,
            "alpha",
            &alpha,
            "src/lib.rs",
            "Tune alpha behavior for the requested change carefully now.",
            vec!["alpha_is_one".to_string()],
        )],
        "edges": [],
        "parallel_groups": [[0]],
        "topological_order": [0],
        "complexity": "Simple",
        "token_budget": 15000,
        "multi_agent_viable": false,
        "estimated_turns": 3,
    })
    .to_string();
    vec![
        text_action(&orient_text(&[&alpha], &[&alpha_test], "Simple")),
        structured_action(&plan),
    ]
}

fn completion_tail() -> Vec<MockAction> {
    vec![
        tool_action("run_tests", json!({"targets": ["alpha_is_one"]})),
        text_action("fixed now"),
        tool_action("task_complete", json!({"summary": "execute done"})),
    ]
}

#[tokio::test]
async fn t13_loop_drains_repeats_into_layer5_hint_and_resets() {
    let mut h = setup_execute("sim47t13", "fix the alpha helper", &INDEXED_FILES, 30, 3).await;
    let mut actions = base_actions(&h).await;
    // Two syntax-broken edits in separate rounds (text separators
    // force round boundaries; distinct broken texts avoid the
    // round-level duplicate-call dedup) → counter reaches 2 →
    // the next round's Layer-5 WARN hint reaches the model; then
    // a corrected edit applies and resets the file's counters.
    actions.push(edit_action("src/lib.rs", ALPHA_OLD, ALPHA_BROKEN));
    actions.push(text_action("still broken"));
    actions.push(edit_action("src/lib.rs", ALPHA_OLD, ALPHA_BROKEN_B));
    actions.push(text_action("trying again"));
    actions.push(edit_action("src/lib.rs", ALPHA_OLD, ALPHA_NEW));
    // A text round so the next SIM step drains the Applied record
    // (resetting counters) before node completion exits EXECUTE.
    actions.push(text_action("done editing"));
    actions.extend(completion_tail());
    actions.extend(plan_tail());
    h.script(actions).await;
    let result = h.run().await;
    assert_eq!(result, LoopResult::TaskComplete);

    let bodies = h.bodies();
    assert!(
        bodies.contains("Pre-flight has blocked 2 edits to src/lib.rs"),
        "stronger correction hint reached the model"
    );
    assert!(
        bodies.contains("pre_flight_syntax"),
        "block surfaced to model"
    );
    assert!(
        h.state.execute_state.preflight_failure_counts.is_empty(),
        "counters reset after clean apply: {:?}",
        h.state.execute_state.preflight_failure_counts
    );
    // Successful apply reset the counters (blob mirrors state).
    let blob: String = h
        .conn
        .query_row(
            "SELECT state_value FROM session_state \
             WHERE state_key = 'execute_preflight_failure_counts' \
             ORDER BY rowid DESC LIMIT 1",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(blob, "[]", "counters reset after clean apply");
    let disk = std::fs::read_to_string(h.fx.dir.join("src/lib.rs")).unwrap();
    assert!(disk.contains("tuned behavior"), "clean edit landed: {disk}");
    h.cleanup();
}

#[tokio::test]
async fn t20_lite_blocked_then_corrected_completes() {
    let mut h = setup_execute("sim47t20", "fix the alpha helper", &INDEXED_FILES, 30, 3).await;
    let mut actions = base_actions(&h).await;
    actions.push(edit_action("src/lib.rs", ALPHA_OLD, ALPHA_BROKEN));
    actions.push(edit_action("src/lib.rs", ALPHA_OLD, ALPHA_NEW));
    actions.extend(completion_tail());
    actions.extend(plan_tail());
    h.script(actions).await;
    let result = h.run().await;
    assert_eq!(result, LoopResult::TaskComplete);
    let disk = std::fs::read_to_string(h.fx.dir.join("src/lib.rs")).unwrap();
    assert!(
        disk.contains("tuned behavior"),
        "corrected edit landed: {disk}"
    );
    assert!(!disk.contains(ALPHA_BROKEN), "broken text never landed");
    h.cleanup();
}
