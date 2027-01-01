#![allow(clippy::unwrap_used, clippy::panic, clippy::expect_used)]
//! Sub-phase 4.1 SIM loop-integration tests (guide T10/T15):
//! a Block verdict skips that turn's model call and injects its
//! instruction into history; with all-pass stubs the turn's
//! SIM_RUN_COMPLETED row precedes its MODEL_CALL_STARTED row.

mod common;

use std::sync::Arc;

use agent_core::types::NodeId;
use common::orient_harness::{
    node_json, orient_text, plan_tail, setup_execute, structured_action, text_action, tool_action,
};
use common::sim_support::{make_runner, pass_specs, spec};
use common::tool_fixture::INDEXED_FILES;
use common::MockAction;
use serde_json::{json, Value};
use session::pha::sim::types::{CheckResult, FailureLayer};
use session::pha::LoopResult;

fn plan_json(nodes: Vec<Value>, edges: Value, groups: Value, topo: Value, multi: bool) -> String {
    json!({
        "nodes": nodes,
        "edges": edges,
        "parallel_groups": groups,
        "topological_order": topo,
        "complexity": "Simple",
        "token_budget": 15000,
        "multi_agent_viable": multi,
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

fn verify_tail() -> MockAction {
    tool_action("task_complete", json!({"summary": "execute done"}))
}

const ALPHA_OLD: &str = "pub fn alpha() -> i32 { 1 }";
const ALPHA_NEW: &str = "pub fn alpha() -> i32 {\n    // 4.1 tuned behavior\n    1\n}";

async fn completing_script(h: &common::orient_harness::Harness) -> Vec<MockAction> {
    let (alpha, alpha_test) = h.names("alpha");
    let plan = plan_json(
        vec![alpha_node(&alpha)],
        json!([]),
        json!([[0]]),
        json!([0]),
        false,
    );
    let mut actions = vec![
        text_action(&orient_text(&[&alpha], &[&alpha_test], "Simple")),
        structured_action(&plan),
        edit_action("src/lib.rs", ALPHA_OLD, ALPHA_NEW),
        run_action(&["alpha_is_one"]),
        text_action("fixed now"),
        verify_tail(),
    ];
    actions.extend(plan_tail());
    actions
}

// ---------- T10: Block skips model call, instruction injected ----------

#[tokio::test]
async fn sim_t10_loop_block_injects_instruction() {
    let mut h = setup_execute("sim10", "fix the alpha helper", &INDEXED_FILES, 20, 3).await;
    let actions = completing_script(&h).await;
    let mut specs = pass_specs();
    specs[3] = spec(CheckResult::Block {
        reason: "drift".to_string(),
        instruction: Some("stop and re-read the plan".to_string()),
    });
    specs[3].once = true;
    let (runner, _) = make_runner(Arc::clone(&h.fx.tracer), 100, specs);
    h.params.sim_runner = Arc::new(runner);
    h.script(actions).await;
    let result = h.run().await;
    assert_eq!(result, LoopResult::TaskComplete);
    assert!(
        h.bodies()
            .contains("[SYSTEM NOTE] stop and re-read the plan"),
        "block instruction landed in a later request"
    );
    assert_eq!(h.state.execute_state.completed_count(), 1);
    h.cleanup();
}

// ---------- T15: SIM row precedes that turn's model call ----------

#[tokio::test]
async fn sim_t15_loop_sim_precedes_model_call() {
    let mut h = setup_execute("sim15", "fix the alpha helper", &INDEXED_FILES, 20, 3).await;
    let actions = completing_script(&h).await;
    h.script(actions).await;
    let result = h.run().await;
    assert_eq!(result, LoopResult::TaskComplete);

    let sim_rows = h.trace_count("SIM_RUN_COMPLETED");
    assert!(sim_rows >= 1, "SIM ran on EXECUTE turns: {sim_rows}");

    let first_model_seq: i64 = h
        .conn
        .query_row(
            "SELECT MIN(sequence_number) FROM action_trace \
             WHERE action_type = 'MODEL_CALL_STARTED' AND phase = 'EXECUTE'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    let first_sim_seq: i64 = h
        .conn
        .query_row(
            "SELECT MIN(sequence_number) FROM action_trace \
             WHERE action_type = 'SIM_RUN_COMPLETED'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert!(
        first_sim_seq < first_model_seq,
        "SIM ({first_sim_seq}) precedes first EXECUTE model call ({first_model_seq})"
    );
    h.cleanup();
}

// ---------- T16 (4.2): real FLAE LAYER_1 block in the loop ----------

#[tokio::test]
async fn sim_t16_loop_flae_layer1_blocks_when_stuck() {
    // Small EXECUTE budget: blocked turns burn it until the limit
    // forces VERIFY (documented behavior).
    let mut h = setup_execute("sim16", "fix the alpha helper", &INDEXED_FILES, 6, 3).await;
    // Seed the stuck history FLAE's adapted LAYER_1 rule reads:
    // run_tests failing in 3 distinct turns, no successful edit,
    // and an entering no-progress streak of 3.
    h.state.execute_state.consecutive_no_progress_turns = 3;
    let sid = h.fx.session_id.to_string();
    // The tracer assigns sequence numbers from its own counter
    // starting at 1; seed far above it so the rows sort newest in
    // the prefetch window.
    let mut seq: i64 = 1_000_000;
    // Turns 90..92: above every ORIENT/PLAN global turn so the
    // seeded failures are the latest turn FLAE classifies.
    for turn in 90..=92u32 {
        seq += 1;
        h.conn
            .execute(
                "INSERT INTO action_trace (trace_id, session_id, turn_number, \
                 sequence_number, phase, action_type, tool_name, tool_output, payload, \
                 created_at) \
                 VALUES (?1, ?2, ?3, ?4, 'EXECUTE', 'TOOL_RESULT', 'run_tests', ?5, ?6, \
                 datetime('now'))",
                rusqlite::params![
                    uuid::Uuid::new_v4().to_string(),
                    sid,
                    turn,
                    seq,
                    r#"{"pass_count":0,"fail_count":1,"results":[]}"#,
                    r#"{"success":false}"#,
                ],
            )
            .unwrap();
    }

    let (alpha, alpha_test) = h.names("alpha");
    let plan = plan_json(
        vec![alpha_node(&alpha)],
        json!([]),
        json!([[0]]),
        json!([0]),
        false,
    );
    let mut actions = vec![
        text_action(&orient_text(&[&alpha], &[&alpha_test], "Simple")),
        structured_action(&plan),
        run_action(&["alpha_is_one"]),
        run_action(&["alpha_is_one"]),
        run_action(&["alpha_is_one"]),
        edit_action("src/lib.rs", ALPHA_OLD, ALPHA_NEW),
        run_action(&["alpha_is_one"]),
        text_action("fixed now"),
        verify_tail(),
    ];
    actions.extend(plan_tail());
    h.script(actions).await;
    // Default harness runner = with_stubs → real FLAE at layer 2.
    let _result = h.run().await;

    // The escalation blocked every EXECUTE turn: BlockThisTurn
    // verdicts were recorded and the model was never called during
    // EXECUTE (the loop-level T8 assertion).
    let execute_model_calls: i64 = h
        .conn
        .query_row(
            "SELECT COUNT(*) FROM action_trace \
             WHERE action_type = 'MODEL_CALL_STARTED' AND phase = 'EXECUTE'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(
        execute_model_calls, 0,
        "LAYER_1-blocked turns never reach the model"
    );
    let mut stmt = h
        .conn
        .prepare("SELECT payload FROM action_trace WHERE action_type = 'SIM_RUN_COMPLETED'")
        .unwrap();
    let payloads: Vec<String> = stmt
        .query_map([], |r| r.get::<_, String>(0))
        .unwrap()
        .filter_map(Result::ok)
        .collect();
    assert!(
        payloads.iter().any(|p| p.contains("BlockThisTurn")),
        "a BlockThisTurn verdict row was recorded: {payloads:?}"
    );
    assert_eq!(
        h.state.execute_state.last_attribution,
        Some(FailureLayer::Layer1)
    );
    assert!(h.state.execute_state.consecutive_no_progress_turns >= 4);
    h.cleanup();
}

// ---------- T16 (4.3): TECCS git checkpoint lands in the loop ----------

#[tokio::test]
async fn sim_t16_loop_teccs_git_checkpoint() {
    // Interval 1 so a checkpoint fires on the first EXECUTE turn
    // after the edit exists (turn 2), guaranteeing a git commit.
    let mut h = setup_execute("sim17", "fix the alpha helper", &INDEXED_FILES, 20, 1).await;
    // Replace the fixture's stub .git with a real repository.
    let _ = std::fs::remove_dir_all(h.fx.dir.join(".git"));
    let dir = h.fx.dir.clone();
    let git = move |args: &[&str]| {
        let out = std::process::Command::new("git")
            .args(args)
            .current_dir(&dir)
            .output()
            .expect("git runs");
        assert!(
            out.status.success(),
            "git {args:?} failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).to_string()
    };
    git(&["init", "-q"]);
    git(&["config", "user.email", "t43@example.com"]);
    git(&["config", "user.name", "T43"]);
    git(&["add", "-A"]);
    git(&["commit", "-qm", "baseline"]);

    // Two EXECUTE turns: turn 1 applies a wrong edit and fails its
    // test (node incomplete → turn ends); turn 2's TECCS evaluation
    // sees the edited file on disk and checkpoints it; then the
    // fix lands and the node completes.
    let (alpha, alpha_test) = h.names("alpha");
    let plan = plan_json(
        vec![alpha_node(&alpha)],
        json!([]),
        json!([[0]]),
        json!([0]),
        false,
    );
    let wrong = "pub fn alpha() -> i32 {\n    99\n}";
    let mut actions = vec![
        text_action(&orient_text(&[&alpha], &[&alpha_test], "Simple")),
        structured_action(&plan),
        edit_action("src/lib.rs", ALPHA_OLD, wrong),
        run_action(&["alpha_is_one"]),
        text_action("still failing"),
        edit_action("src/lib.rs", wrong, ALPHA_NEW),
        run_action(&["alpha_is_one"]),
        text_action("fixed now"),
        verify_tail(),
    ];
    actions.extend(plan_tail());
    h.script(actions).await;
    let result = h.run().await;
    assert_eq!(result, LoopResult::TaskComplete);

    // A TECCS checkpoint commit exists in the fixture repo.
    let log = git(&["log", "--format=%B"]);
    assert!(
        log.contains("chore(agent-checkpoint):"),
        "checkpoint commit in git log:\n{log}"
    );

    // Hash persisted in session_state (guide T14).
    let blob: String = h
        .conn
        .query_row(
            "SELECT state_value FROM session_state \
             WHERE state_key = 'execute_checkpoint_commits' \
             ORDER BY rowid DESC LIMIT 1",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let commits: Vec<String> = serde_json::from_str(&blob).unwrap();
    assert!(
        !commits.is_empty() && commits[0].len() == 40,
        "checkpoint hashes persisted: {commits:?}"
    );

    // Rich CHECKPOINT payload (guide T15): at least one TECCS row
    // carries trigger + pevg + frozen fields.
    let mut stmt = h
        .conn
        .prepare("SELECT payload FROM action_trace WHERE action_type = 'CHECKPOINT'")
        .unwrap();
    let payloads: Vec<String> = stmt
        .query_map([], |r| r.get::<_, String>(0))
        .unwrap()
        .filter_map(Result::ok)
        .collect();
    assert!(
        payloads.iter().any(|p| {
            p.contains("\"trigger_reason\"")
                && p.contains("\"pevg_at_checkpoint\":")
                && !p.contains("\"pevg_at_checkpoint\":null")
                && p.contains("\"frozen_solution_detected\"")
        }),
        "a rich TECCS CHECKPOINT payload was recorded: {payloads:?}"
    );
    h.cleanup();
}

// ---------- T13/T16/T17 (4.4): LAYER_2 escalation end-to-end ----------

#[tokio::test]
async fn sim_t17_loop_layer2_escalation_consumed() {
    // Turn 1: wrong edit + failing test. Turn 2's SIM classifies
    // LAYER_2 → escalation applies to turn 2's model call (Tier 3
    // override); the fix lands and the node completes.
    let mut h = setup_execute("sim44", "fix the alpha helper", &INDEXED_FILES, 20, 3).await;
    let (alpha, alpha_test) = h.names("alpha");
    let plan = plan_json(
        vec![alpha_node(&alpha)],
        json!([]),
        json!([[0]]),
        json!([0]),
        false,
    );
    let wrong = "pub fn alpha() -> i32 {\n    99\n}";
    let mut actions = vec![
        text_action(&orient_text(&[&alpha], &[&alpha_test], "Simple")),
        structured_action(&plan),
        edit_action("src/lib.rs", ALPHA_OLD, wrong),
        run_action(&["alpha_is_one"]),
        text_action("still failing"),
        edit_action("src/lib.rs", wrong, ALPHA_NEW),
        run_action(&["alpha_is_one"]),
        text_action("fixed now"),
        verify_tail(),
    ];
    actions.extend(plan_tail());
    h.script(actions).await;
    let result = h.run().await;
    assert_eq!(result, LoopResult::TaskComplete);

    // Retry budgets incremented exactly once (guide T8/T13).
    assert_eq!(h.state.execute_state.retry_count_this_session, 1);
    assert_eq!(
        h.state
            .execute_state
            .retry_count_per_node
            .get(&NodeId(0))
            .copied(),
        Some(1)
    );
    // Pending consumed after the escalated turn (cooldown 1):
    // normal routing resumes next turn (guide T13).
    assert_eq!(h.state.execute_state.pending_model_escalation, None);
    assert_eq!(h.state.execute_state.escalation_cooldown_turns_remaining, 0);
    assert_eq!(
        h.state.execute_state.last_attribution,
        Some(FailureLayer::Layer2)
    );

    // MODEL_TIER_ESCALATION trace row (guide T17).
    let payload: String = h
        .conn
        .query_row(
            "SELECT payload FROM action_trace \
             WHERE action_type = 'MODEL_TIER_ESCALATION' \
             ORDER BY sequence_number DESC LIMIT 1",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert!(payload.contains("\"from_tier\":2"), "{payload}");
    assert!(payload.contains("\"to_tier\":3"), "{payload}");
    assert!(payload.contains("LAYER_2"), "{payload}");
    assert!(payload.contains("\"retry_count_this_node\":1"), "{payload}");
    assert!(
        payload.contains("\"retry_count_this_session\":1"),
        "{payload}"
    );
    assert!(payload.contains("\"pevg_at_escalation\":"), "{payload}");

    // Model override reached the wire (guide T16): turn 1 ran the
    // normal EXECUTE Tier-2 model, the escalated turn Tier 3.
    let mut stmt = h
        .conn
        .prepare(
            "SELECT payload FROM action_trace \
             WHERE action_type = 'MODEL_CALL_STARTED' AND phase = 'EXECUTE'",
        )
        .unwrap();
    let payloads: Vec<String> = stmt
        .query_map([], |r| r.get::<_, String>(0))
        .unwrap()
        .filter_map(Result::ok)
        .collect();
    assert!(
        payloads.iter().any(|p| p.contains("test-model-t2")),
        "normal EXECUTE routing is Tier 2: {payloads:?}"
    );
    assert!(
        payloads.iter().any(|p| p.contains("test-model-t3")),
        "escalated turn used the Tier 3 override: {payloads:?}"
    );

    // Retry budget persisted in session_state blobs (resume-safe).
    let blob: String = h
        .conn
        .query_row(
            "SELECT state_value FROM session_state \
             WHERE state_key = 'execute_retry_count_this_session' \
             ORDER BY rowid DESC LIMIT 1",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(blob, "1");
    h.cleanup();
}
