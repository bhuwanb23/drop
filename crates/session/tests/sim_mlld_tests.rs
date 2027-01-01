#![allow(clippy::unwrap_used, clippy::panic, clippy::expect_used)]
//! Sub-phase 4.6 MLLD tests (guide T1–T20 adapted): Edit-Test
//! protection, exact repeats, semantic entity/search grouping,
//! the three oscillations, PEVG + consecutive-streak adjustment
//! ladder, TECCS coordination, loop-side embedding fill, and
//! harness-level counter/block behavior. T19 is the live smoke.

mod common;

use std::collections::HashMap;
use std::sync::Mutex;

use common::orient_harness::{
    node_json, orient_text, plan_tail, setup_execute, structured_action, text_action, tool_action,
};
use common::sim_support::{loop_record, CtxFixture};
use common::tool_fixture::INDEXED_FILES;
use common::MockAction;
use knowledge::embed::{EmbedError, EmbeddingProvider};
use serde_json::{json, Value};
use session::pha::sim::context::ensure_embeddings;
use session::pha::sim::mlld::{MlldCheck, MlldConfig};
use session::pha::sim::pevg::{PevgEstimate, PevgState};
use session::pha::sim::teccs::{TECCSCheck, TeccsConfig};
use session::pha::sim::types::{
    CheckOutcome, CheckResult, CheckpointTrigger, FailureLayer, SIMCheck,
};
use session::pha::LoopResult;

fn mlld() -> MlldCheck {
    MlldCheck::new(MlldConfig::default())
}

fn outcome(fx: &CtxFixture) -> CheckOutcome {
    mlld().check_full(&fx.ctx())
}

fn ok() -> Value {
    json!({"status": "ok"})
}

fn edit(turn: u32, path: &str, new_text: &str) -> session::pha::sim::ToolCallRecord {
    loop_record(
        "edit_file",
        turn,
        json!({"path": path, "old_text": "old", "new_text": new_text}),
        Some(ok()),
    )
}

fn run_tests(turn: u32, fails: &[&str]) -> session::pha::sim::ToolCallRecord {
    let results: Vec<Value> = fails
        .iter()
        .map(|f| json!({"name": f, "status": "failed"}))
        .collect();
    loop_record(
        "run_tests",
        turn,
        json!({"targets": ["alpha_is_one"]}),
        Some(json!({"result": {"results": results}})),
    )
}

fn get_ent(turn: u32, name: &str, body: bool, variant: u32) -> session::pha::sim::ToolCallRecord {
    loop_record(
        "get_entity",
        turn,
        json!({"name": name, "include_body": body}),
        Some(json!({"v": variant})),
    )
}

fn warn_message(out: &CheckOutcome) -> &str {
    match &out.result {
        CheckResult::Warn { message, .. } => message,
        other => panic!("expected Warn, got {other:?}"),
    }
}

const AUTH: (&str, &str) = ("src/auth/token.rs", "auth::token::validate");

fn auth_fx() -> CtxFixture {
    let mut fx = CtxFixture::new();
    fx.with_node(AUTH.0, AUTH.1);
    fx
}

// T1: healthy Edit→Test cycle with varying content is protected,
// even though the same tests fail every round.
#[test]
fn t1_healthy_edit_test_cycle_protected() {
    let mut fx = auth_fx();
    fx.loop_window = vec![
        edit(1, "src/auth/token.rs", "v1"),
        run_tests(1, &["auth::tests::t"]),
        edit(2, "src/auth/token.rs", "v2"),
        run_tests(2, &["auth::tests::t"]),
        edit(3, "src/auth/token.rs", "v3"),
        run_tests(3, &["auth::tests::t"]),
    ];
    let out = outcome(&fx);
    assert_eq!(out.result, CheckResult::Pass);
    assert!(out.loop_signal.is_none());
}

// T2: identical-content edits fail protection and trip exact-repeat.
#[test]
fn t2_identical_edits_exact_warn() {
    let mut fx = auth_fx();
    fx.loop_window = vec![
        edit(1, "src/auth/token.rs", "same"),
        run_tests(1, &["auth::tests::t"]),
        edit(2, "src/auth/token.rs", "same"),
        run_tests(2, &["auth::tests::t"]),
        edit(3, "src/auth/token.rs", "same"),
        run_tests(3, &["auth::tests::t"]),
    ];
    let out = outcome(&fx);
    assert!(
        warn_message(&out).contains("exact repeat"),
        "{}",
        warn_message(&out)
    );
    assert_eq!(out.loop_signal.unwrap().severity.label(), "MEDIUM");
}

// T3: exact get_entity ×4 (same args + result) → MEDIUM Warn.
#[test]
fn t3_exact_entity_four_times_warns() {
    let mut fx = auth_fx();
    fx.loop_window = (1..=4)
        .map(|t| {
            loop_record(
                "get_entity",
                t,
                json!({"name": "auth::token::validate", "include_body": true}),
                Some(json!({"body": "fn validate() {}"})),
            )
        })
        .collect();
    let out = outcome(&fx);
    assert!(warn_message(&out).contains("exact repeat"));
}

// T4: same args, differing result hashes → no exact finding.
#[test]
fn t4_differing_results_no_exact() {
    let mut fx = auth_fx();
    fx.loop_window = (1..=4)
        .map(|t| {
            loop_record(
                "get_file",
                t,
                json!({"path": "src/auth/token.rs"}),
                Some(json!({"content": format!("rev-{t}")})),
            )
        })
        .collect();
    let out = outcome(&fx);
    assert_eq!(out.result, CheckResult::Pass);
    assert!(out.loop_signal.is_none(), "signal: {:?}", out.loop_signal);
}

// T5: differently-spelled reads of one entity group semantically;
// LOW stays Pass+signal, STALLED escalates to Warn.
#[test]
fn t5_semantic_entity_variants() {
    let mut fx = auth_fx();
    fx.loop_window = vec![
        get_ent(1, "validate", false, 1),
        get_ent(2, "auth::token::validate", true, 2),
        get_ent(3, "token::validate", false, 3),
    ];
    let out = outcome(&fx);
    assert_eq!(out.result, CheckResult::Pass);
    assert_eq!(out.loop_signal.unwrap().severity.label(), "LOW");

    fx.last_pevg = Some(PevgEstimate::restored(0.05, PevgState::Stalled));
    let out = outcome(&fx);
    let msg = warn_message(&out);
    assert!(msg.contains("semantic entity repeat"), "{msg}");
    assert!(
        msg.contains("get_entity(\"auth::token::validate\""),
        "{msg}"
    );
}

// T6: cosine-clustered searches (lexically disjoint, embeddings
// near-identical) group semantically; STALLED → Warn.
#[test]
fn t6_cosine_search_cluster() {
    let mut fx = auth_fx();
    let queries = [
        "alpha bravo charlie",
        "delta echo foxtrot",
        "golf hotel india",
    ];
    for (i, q) in queries.iter().enumerate() {
        fx.embedding_cache
            .insert((*q).to_string(), vec![1.0, 0.01 * i as f32, 0.0]);
    }
    fx.loop_window = queries
        .iter()
        .enumerate()
        .map(|(i, q)| {
            loop_record(
                "search_code",
                i as u32 + 1,
                json!({"query": q}),
                Some(json!({"hits": [i]})),
            )
        })
        .collect();
    let out = outcome(&fx);
    assert_eq!(out.result, CheckResult::Pass);
    assert_eq!(out.loop_signal.unwrap().severity.label(), "LOW");

    fx.last_pevg = Some(PevgEstimate::restored(0.05, PevgState::Stalled));
    let out = outcome(&fx);
    assert!(warn_message(&out).contains("semantic search repeat"));
}

// T7: Pattern 1 — fail sets cycle A → B → A without improvement.
#[test]
fn t7_pattern1_fail_set_cycle() {
    let mut fx = auth_fx();
    fx.loop_window = vec![
        run_tests(1, &["a_test", "b_test"]),
        run_tests(2, &["c_test"]),
        run_tests(3, &["a_test", "b_test"]),
    ];
    let out = outcome(&fx);
    assert!(warn_message(&out).contains("test oscillation"));
}

// T8: Pattern 2 — edit content A → B → A blocks with edit_revert.
#[test]
fn t8_pattern2_edit_revert_blocks() {
    let mut fx = auth_fx();
    fx.loop_window = vec![
        edit(1, "src/auth/token.rs", "content-one"),
        edit(2, "src/auth/token.rs", "content-two"),
        edit(3, "src/auth/token.rs", "content-one"),
    ];
    let out = outcome(&fx);
    let CheckResult::Block { instruction, .. } = &out.result else {
        panic!("expected Block, got {:?}", out.result);
    };
    let instruction = instruction.as_deref().unwrap();
    let h1 = agent_core::trace::sha256_hex(b"content-one");
    let h2 = agent_core::trace::sha256_hex(b"content-two");
    assert!(instruction.contains(&h1[..8]), "{instruction}");
    assert!(instruction.contains(&h2[..8]), "{instruction}");
    assert!(
        instruction.contains("get_file('src/auth/token.rs', full=true)"),
        "{instruction}"
    );
    let signal = out.loop_signal.unwrap();
    assert!(signal.edit_revert);
    assert_eq!(signal.severity.label(), "HIGH");
}

// T9: HEALTHY PEVG suppresses a LOW finding to Pass (signal kept).
#[test]
fn t9_healthy_suppresses_low() {
    let mut fx = auth_fx();
    fx.loop_window = vec![
        get_ent(1, "validate", false, 1),
        get_ent(2, "auth::token::validate", true, 2),
        get_ent(3, "token::validate", false, 3),
    ];
    fx.last_pevg = Some(PevgEstimate::restored(0.9, PevgState::Healthy));
    let out = outcome(&fx);
    assert_eq!(out.result, CheckResult::Pass);
    assert_eq!(out.loop_signal.unwrap().severity.label(), "LOW");
}

// T10: STALLED PEVG escalates a MEDIUM base to a HIGH Block.
#[test]
fn t10_stalled_escalates_medium_to_block() {
    let mut fx = auth_fx();
    fx.loop_window = (1..=3)
        .map(|t| {
            loop_record(
                "get_file",
                t,
                json!({"path": "src/auth/token.rs"}),
                Some(json!({"content": "same"})),
            )
        })
        .collect();
    fx.last_pevg = Some(PevgEstimate::restored(0.05, PevgState::Stalled));
    let out = outcome(&fx);
    assert!(
        matches!(out.result, CheckResult::Block { .. }),
        "{:?}",
        out.result
    );
    assert_eq!(out.loop_signal.unwrap().severity.label(), "MEDIUM");
}

// T11: consecutive-loop streak escalates base/+1/+2 at 0/2/4.
#[test]
fn t11_consecutive_streak_ladder() {
    let mut fx = auth_fx();
    fx.loop_window = vec![
        get_ent(1, "validate", false, 1),
        get_ent(2, "auth::token::validate", true, 2),
        get_ent(3, "token::validate", false, 3),
    ];
    fx.loop_turns = 0;
    let out = outcome(&fx);
    assert_eq!(out.result, CheckResult::Pass, "streak 0 → base LOW");
    fx.loop_turns = 2;
    let out = outcome(&fx);
    assert!(
        matches!(out.result, CheckResult::Warn { .. }),
        "streak 2 → +1"
    );
    fx.loop_turns = 4;
    let out = outcome(&fx);
    assert!(
        matches!(out.result, CheckResult::Block { .. }),
        "streak 4 → +2 Block, got {:?}",
        out.result
    );
}

// T13: TECCS honors Layer 4's one-shot request, bypassing cooldown.
#[test]
fn t13_teccs_layer4_request_bypasses_cooldown() {
    let mut fx = auth_fx();
    fx.teccs_requested = true;
    let mut ctx = fx.ctx();
    ctx.last_checkpoint_turn = ctx.turn_number; // cooldown fully active
    let check = TECCSCheck::new(TeccsConfig::default());
    match check.check(&ctx) {
        CheckResult::Checkpoint { trigger, .. } => {
            assert_eq!(trigger, CheckpointTrigger::RequestedByLayer4);
            assert_eq!(trigger.as_str(), "LAYER4_REQUESTED");
        }
        other => panic!("expected Checkpoint, got {other:?}"),
    }
}

// T15: ensure_embeddings batches distinct missing queries once.
struct CountingProvider {
    calls: Mutex<usize>,
}

impl EmbeddingProvider for CountingProvider {
    fn model_name(&self) -> &str {
        "fake"
    }
    fn dimensions(&self) -> usize {
        3
    }
    fn asymmetric(&self) -> bool {
        false
    }
    fn embed_batch(&self, texts: &[String]) -> Result<Vec<Vec<f32>>, EmbedError> {
        *self.calls.lock().unwrap() += 1;
        Ok(texts.iter().map(|_| vec![1.0, 0.0, 0.0]).collect())
    }
}

#[test]
fn t15_ensure_embeddings_batches_once() {
    let provider = CountingProvider {
        calls: Mutex::new(0),
    };
    let mut cache: HashMap<String, Vec<f32>> = HashMap::new();
    let queries = vec![
        "same query".to_string(),
        "same query".to_string(),
        "other query".to_string(),
        "same query".to_string(),
    ];
    ensure_embeddings(Some(&provider), &mut cache, &queries);
    assert_eq!(*provider.calls.lock().unwrap(), 1);
    assert_eq!(cache.len(), 2);
    ensure_embeddings(Some(&provider), &mut cache, &queries);
    assert_eq!(*provider.calls.lock().unwrap(), 1, "all cached");
    ensure_embeddings(None, &mut cache, &queries);
    assert_eq!(*provider.calls.lock().unwrap(), 1, "None provider no-op");
}

// T16: LAYER_4 attribution softens run_command exact repeats.
#[test]
fn t16_layer4_leniency_run_command() {
    let mut fx = auth_fx();
    fx.loop_window = (1..=3)
        .map(|t| {
            loop_record(
                "run_command",
                t,
                json!({"command": "cargo test"}),
                Some(json!({"exit": 0})),
            )
        })
        .collect();
    let out = outcome(&fx);
    assert!(matches!(out.result, CheckResult::Warn { .. }), "control");

    fx.last_attribution = Some(FailureLayer::Layer4);
    let out = outcome(&fx);
    assert_eq!(out.result, CheckResult::Pass, "softened to LOW");
    assert_eq!(out.loop_signal.unwrap().severity.label(), "LOW");
}

// T17: Pattern 3 — search, edit + failing test, same search again.
#[test]
fn t17_pattern3_search_oscillation() {
    let mut fx = auth_fx();
    let search = |turn: u32| {
        loop_record(
            "search_code",
            turn,
            json!({"query": "validate token expiry handling"}),
            Some(json!({"hits": []})),
        )
    };
    fx.loop_window = vec![
        search(1),
        edit(2, "src/auth/token.rs", "changed-once"),
        run_tests(5, &["auth::tests::t"]),
        search(6),
    ];
    let out = outcome(&fx);
    assert_eq!(out.result, CheckResult::Pass);
    let signal = out.loop_signal.expect("P3 signal");
    assert_eq!(signal.severity.label(), "LOW");

    fx.last_pevg = Some(PevgEstimate::restored(0.05, PevgState::Stalled));
    let out = outcome(&fx);
    assert!(warn_message(&out).contains("search oscillation"));
}

// T18: complex clean session — varied reads/searches, one edit,
// improving tests → Pass, no signal.
#[test]
fn t18_clean_session_passes() {
    let mut fx = auth_fx();
    fx.with_node("src/api/middleware.rs", "api::middleware::guard");
    fx.loop_window = vec![
        loop_record(
            "search_code",
            1,
            json!({"query": "jwt expiry utc now"}),
            Some(json!({"hits": [1]})),
        ),
        get_ent(2, "validate", true, 1),
        loop_record(
            "search_code",
            3,
            json!({"query": "refresh token rotation policy"}),
            Some(json!({"hits": [2]})),
        ),
        edit(4, "src/auth/token.rs", "the fix"),
        run_tests(5, &[]),
        loop_record(
            "get_entity",
            6,
            json!({"name": "guard", "include_body": false}),
            Some(json!({"v": 9})),
        ),
    ];
    let out = outcome(&fx);
    assert_eq!(out.result, CheckResult::Pass);
    assert!(out.loop_signal.is_none(), "signal: {:?}", out.loop_signal);
}

// T20: combined patterns aggregate to max severity and the
// message lists every firing pattern.
#[test]
fn t20_combined_patterns_listed() {
    let mut fx = auth_fx();
    fx.loop_window = vec![
        loop_record(
            "get_file",
            1,
            json!({"path": "src/auth/token.rs"}),
            Some(json!({"content": "same"})),
        ),
        loop_record(
            "get_file",
            2,
            json!({"path": "src/auth/token.rs"}),
            Some(json!({"content": "same"})),
        ),
        loop_record(
            "get_file",
            3,
            json!({"path": "src/auth/token.rs"}),
            Some(json!({"content": "same"})),
        ),
        get_ent(4, "validate", false, 1),
        get_ent(5, "auth::token::validate", true, 2),
        run_tests(6, &["a_test", "b_test"]),
        run_tests(7, &["c_test"]),
        run_tests(8, &["a_test", "b_test"]),
    ];
    let out = outcome(&fx);
    let msg = warn_message(&out);
    assert!(msg.contains("exact repeat"), "{msg}");
    assert!(msg.contains("test oscillation"), "{msg}");
    assert_eq!(out.loop_signal.unwrap().severity.label(), "MEDIUM");
}

// ---------- loop-level (harness) ----------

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

const ALPHA_OLD: &str = "pub fn alpha() -> i32 { 1 }";
const ALPHA_NEW: &str = "pub fn alpha() -> i32 {\n    // tuned behavior\n    1\n}";

fn edit_action(path: &str, old: &str, new: &str) -> MockAction {
    tool_action(
        "edit_file",
        json!({"path": path, "old_text": old, "new_text": new}),
    )
}

// T12: repeated identical reads grow the loop counter across
// EXECUTE turns; after the window ages past them a clean Pass
// resets it to 0 (blob mirrors state).
#[tokio::test]
async fn t12_loop_counter_grows_then_resets() {
    let mut h = setup_execute("sim46t12", "fix the alpha helper", &INDEXED_FILES, 30, 3).await;
    let mut actions = base_actions(&h).await;
    // 4 repeats: the first (cache-cold) result envelope differs,
    // the warm-cache group of 3 identical results trips exact.
    for i in 0..4 {
        actions.push(tool_action("get_file", json!({"path": "src/lib.rs"})));
        actions.push(text_action(&format!("read {i}")));
    }
    actions.push(tool_action(
        "run_tests",
        json!({"targets": ["alpha_is_one"]}),
    ));
    for i in 0..16 {
        actions.push(text_action(&format!("thinking {i}")));
    }
    actions.push(edit_action("src/lib.rs", ALPHA_OLD, ALPHA_NEW));
    actions.push(tool_action(
        "run_tests",
        json!({"targets": ["alpha_is_one"]}),
    ));
    actions.push(text_action("fixed now"));
    actions.push(tool_action("task_complete", json!({"summary": "done"})));
    actions.extend(plan_tail());
    h.script(actions).await;
    let result = h.run().await;
    assert_eq!(result, LoopResult::TaskComplete);

    // The loop fired mid-run (MLLD Warn/Block rows in trace —
    // STALLED PEVG escalates the exact MEDIUM to BLOCK here)…
    let fired_rows: i64 = h
        .conn
        .query_row(
            "SELECT COUNT(*) FROM action_trace \
             WHERE sim_check = 'MLLD' AND sim_verdict IN ('WARN', 'BLOCK')",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert!(
        fired_rows >= 1,
        "expected MLLD firing rows, got {fired_rows}"
    );
    // …and the clean Pass after aging-out reset the counter.
    assert_eq!(h.state.execute_state.consecutive_loop_turns, 0);
    let blob: String = h
        .conn
        .query_row(
            "SELECT state_value FROM session_state \
             WHERE state_key = 'execute_consecutive_loop_turns' \
             ORDER BY rowid DESC LIMIT 1",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(blob, "0");
    h.cleanup();
}

// T14: Pattern-2 edits with failing tests between them Block at
// Layer 4; the instruction reaches the next request, the model
// call is skipped that turn, and TECCS writes a LAYER4_REQUESTED
// checkpoint on the following turn.
#[tokio::test]
async fn t14_loop_edit_revert_block_and_checkpoint() {
    let mut h = setup_execute("sim46t14", "fix the alpha helper", &INDEXED_FILES, 30, 3).await;
    let v1 = "pub fn alpha() -> i32 {\n    // v1\n    2\n}";
    let v2 = "pub fn alpha() -> i32 {\n    // v2\n    3\n}";
    let wc = "pub fn alpha() -> i32 {\n    // tuned behavior\n    1\n}";
    let mut actions = base_actions(&h).await;
    actions.push(edit_action("src/lib.rs", ALPHA_OLD, v1));
    actions.push(tool_action(
        "run_tests",
        json!({"targets": ["alpha_is_one"]}),
    ));
    actions.push(edit_action("src/lib.rs", v1, v2));
    actions.push(tool_action(
        "run_tests",
        json!({"targets": ["alpha_is_one"]}),
    ));
    actions.push(edit_action("src/lib.rs", v2, v1));
    for i in 0..16 {
        actions.push(text_action(&format!("recovering {i}")));
    }
    actions.push(edit_action("src/lib.rs", v1, wc));
    actions.push(tool_action(
        "run_tests",
        json!({"targets": ["alpha_is_one"]}),
    ));
    actions.push(text_action("fixed now"));
    actions.push(tool_action("task_complete", json!({"summary": "done"})));
    actions.extend(plan_tail());
    h.script(actions).await;
    let result = h.run().await;
    assert_eq!(result, LoopResult::TaskComplete);

    // Block instruction reached a request body.
    let bodies = h.bodies();
    assert!(bodies.contains("[SYSTEM NOTE]"), "block note injected");
    assert!(
        bodies.contains("get_file('src/lib.rs', full=true)"),
        "P2 instruction content present"
    );
    // MLLD Block row recorded.
    let blocks: i64 = h
        .conn
        .query_row(
            "SELECT COUNT(*) FROM action_trace \
             WHERE sim_check = 'MLLD' AND sim_verdict = 'BLOCK'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert!(blocks >= 1, "expected MLLD BLOCK rows, got {blocks}");
    // TECCS consumed the request: a LAYER4_REQUESTED checkpoint row.
    let checkpoints: i64 = h
        .conn
        .query_row(
            "SELECT COUNT(*) FROM action_trace \
             WHERE action_type = 'CHECKPOINT' AND payload LIKE '%LAYER4_REQUESTED%'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert!(
        checkpoints >= 1,
        "expected LAYER4_REQUESTED checkpoint, got {checkpoints}"
    );
    assert!(!h.state.execute_state.teccs_trigger_requested);
    h.cleanup();
}
