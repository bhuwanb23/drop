#![allow(clippy::unwrap_used, clippy::panic, clippy::expect_used)]
//! Sub-phase 3.8 resume tests (T1, T2, T4, T9–T13, T18):
//! checkpoint writer, interruption, loader, history replay.
//! Verifier units live in resume_tests2.rs; CLI tests in
//! agent-cli's resume_cli_tests.rs.

mod common;

use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;

use agent_core::types::{BudgetState, NodeId, Phase};
use common::orient_harness::{
    node_json, orient_text, plan_tail, setup_execute, structured_action, text_action, tool_action,
    Harness,
};
use common::tool_fixture::INDEXED_FILES;
use common::{test_assignment, MockAction};
use serde_json::{json, Value};
use session::pha::context::BudgetPin;
use session::pha::hints::build_execute_hints;
use session::pha::history_replay::{reentry_message, replay_phase_messages};
use session::pha::resume::{load_resume_state, ResumeOptions, ResumedSession};
use session::pha::LoopResult;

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

fn alpha_node(alpha: &str) -> Value {
    node_json(
        0,
        "alpha",
        alpha,
        "src/lib.rs",
        "Tune alpha behavior for the requested change carefully now.",
        vec!["alpha_is_one".to_string()],
    )
}

fn edit_action(path: &str, old: &str, new: &str) -> MockAction {
    tool_action(
        "edit_file",
        json!({"path": path, "old_text": old, "new_text": new}),
    )
}

fn run_action(targets: &[&str]) -> MockAction {
    tool_action("run_tests", json!({"targets": targets}))
}

fn tc_action(summary: &str) -> MockAction {
    tool_action("task_complete", json!({"summary": summary}))
}

const ALPHA_OLD: &str = "pub fn alpha() -> i32 { 1 }";
const ALPHA_NEW: &str = "pub fn alpha() -> i32 {\n    // 3.8 tuned behavior\n    1\n}";

fn single_alpha_plan(alpha: &str) -> String {
    plan_json(vec![alpha_node(alpha)], json!([]), json!([[0]]), json!([0]))
}

fn default_opts() -> ResumeOptions {
    ResumeOptions {
        budget_override: None,
        config_budget: 35_000,
        restart_phase: None,
    }
}

fn load(h: &Harness, opts: &ResumeOptions) -> ResumedSession {
    load_resume_state(
        &h.conn,
        &h.fx.session_id,
        &h.config.phases,
        &test_assignment(),
        Arc::clone(&h.fx.tracer),
        opts,
    )
    .unwrap()
}

/// Interrupted harness: cancel flips once the first CHECKPOINT
/// trace row lands (EXECUTE interval=1), so the loop exits via
/// the interruption arm with HALTED + USER_CTRL_C.
async fn interrupted_harness(tag: &str) -> Harness {
    let mut h = setup_execute(tag, "fix the alpha helper", &INDEXED_FILES, 20, 1).await;
    h.state.phase_limits.verify_max = 5;
    let (alpha, alpha_test) = h.names("alpha");
    let mut actions = vec![
        text_action(&orient_text(&[&alpha], &[&alpha_test], "Simple")),
        structured_action(&single_alpha_plan(&alpha)),
        edit_action("src/lib.rs", ALPHA_OLD, ALPHA_NEW),
        run_action(&["alpha_is_one"]),
        text_action("node done"),
        // VERIFY turns run the real suite (compile+test) —
        // slow enough for the cancel flip to land mid-VERIFY.
        run_action(&[]),
        run_action(&[]),
        tc_action("execute done"),
    ];
    actions.extend(plan_tail());
    h.script(actions).await;
    let cancel = Arc::clone(&h.params.cancel);
    // Flip cancel when the EXECUTE edit lands on disk: the
    // turn (edit -> run_tests -> text) is still in flight, so
    // the loop-top check interrupts right after it with the
    // node completed. File polling avoids DB lock contention.
    let edited_file = h.fx.dir.join("src/lib.rs");
    tokio::spawn(async move {
        for _ in 0..20_000 {
            let landed = std::fs::read_to_string(&edited_file)
                .is_ok_and(|c| c.contains("3.8 tuned behavior"));
            if landed {
                break;
            }
            tokio::time::sleep(Duration::from_millis(2)).await;
        }
        cancel.store(true, Ordering::SeqCst);
    });
    let result = h.run().await;
    assert_eq!(result, LoopResult::Interrupted);
    h
}

/// T9+T10 — trace replay rebuilds Assistant/Tool pairs for the
/// EXECUTE phase; a tiny token budget trims the oldest pairs.
#[tokio::test]
async fn t9_t10_history_replay_and_trim() {
    let h = interrupted_harness("r9").await;
    let full = replay_phase_messages(&h.conn, &h.fx.session_id, Phase::Execute, 100_000);
    assert!(!full.is_empty(), "replay produced no messages");
    assert_ne!(
        format!("{:?}", full[0].role),
        "Tool",
        "leading orphan Tool message"
    );
    let has_edit_call = full
        .iter()
        .any(|m| m.tool_calls.iter().any(|c| c.tool_name == "edit_file"));
    assert!(has_edit_call, "no edit_file tool call in replay");
    let has_tool_result = full
        .iter()
        .any(|m| format!("{:?}", m.role) == "Tool" && m.content.contains("src/lib.rs"));
    assert!(has_tool_result, "no Tool result mentioning src/lib.rs");
    let assistant_calls: usize = full.iter().map(|m| m.tool_calls.len()).sum();
    let tool_msgs = full
        .iter()
        .filter(|m| format!("{:?}", m.role) == "Tool")
        .count();
    assert!(
        tool_msgs >= 1 && assistant_calls >= tool_msgs,
        "pairing broken"
    );

    let trimmed = replay_phase_messages(&h.conn, &h.fx.session_id, Phase::Execute, 1);
    assert!(
        trimmed.len() < full.len(),
        "trim did not shrink: {} !< {}",
        trimmed.len(),
        full.len()
    );
    h.cleanup();
}

/// T11+T12+T13 — re-entry message + hints reflect restored state;
/// budget override preserves tokens_used; restart-phase resets.
#[tokio::test]
async fn t11_t12_t13_reentry_budget_restart() {
    let h = interrupted_harness("r11").await;
    let (alpha, _alpha_test) = h.names("alpha");

    // T11: EXECUTE re-entry text + first-turn flag from attempts.
    let mut resumed = load(&h, &default_opts());
    resumed.state.current_phase = Phase::Execute;
    let message = reentry_message(&resumed.state);
    assert!(
        message.content.contains('\u{2713}'),
        "reentry: {}",
        message.content
    );
    assert!(
        message.content.contains(&alpha),
        "reentry: {}",
        message.content
    );
    // Mid-node resume view: node 0 open again, attempt restored.
    resumed
        .state
        .execute_state
        .completed_node_ids
        .remove(&NodeId(0));
    resumed.state.execute_state.current_node_index = 0;
    resumed.state.execute_state.all_nodes_complete = false;
    let pin = BudgetPin {
        state: BudgetState::Nominal,
        pct_used: 0,
    };
    let hints = build_execute_hints(&resumed.state, Some(&h.conn), &pin, &[]);
    assert!(
        !hints.is_node_first_turn,
        "attempts should restore first-turn=false"
    );

    // T12: budget override adopts 50k, tokens_used preserved.
    h.conn
        .execute(
            "UPDATE sessions SET tokens_used = 20000 WHERE session_id = ?1",
            rusqlite::params![h.fx.session_id.to_string()],
        )
        .unwrap();
    let no_override = load(&h, &default_opts());
    assert_eq!(no_override.budget.task_budget, 100_000);
    assert_eq!(no_override.budget.tokens_used, 20_000);
    let mut opts = default_opts();
    opts.budget_override = Some(50_000);
    let overridden = load(&h, &opts);
    assert_eq!(overridden.budget.task_budget, 50_000);
    assert_eq!(overridden.budget.tokens_used, 20_000);
    assert!(overridden.budget_was_raised);

    // T13: restart-phase PLAN resets phase + plan step.
    let mut opts = default_opts();
    opts.restart_phase = Some(Phase::Plan);
    let restarted = load(&h, &opts);
    assert_eq!(restarted.state.current_phase, Phase::Plan);
    assert_eq!(
        format!("{:?}", restarted.state.plan_state.plan_step),
        "Combined"
    );
    h.cleanup();
}
