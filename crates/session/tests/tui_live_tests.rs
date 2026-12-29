#![allow(clippy::unwrap_used, clippy::panic, clippy::expect_used)]
//! Sub-phase 3.9 producer-stream test: a full scripted
//! ORIENT→PLAN→EXECUTE→VERIFY session driven with a
//! channel-backed tracer must emit the live `StateUpdate`
//! sequence the TUI consumes (Turns increments, TokensConsumed
//! incl. plan-budget adoption, model-call flags, TDG progress,
//! phase changes, and SessionComplete after SessionEnded).

mod common;

use std::sync::atomic::AtomicU32;
use std::sync::{mpsc, Arc};

use agent_core::trace::{StateUpdate, TraceEvent, Tracer};
use agent_core::types::{CompletionVerdict, Phase, SessionStatus};
use common::orient_harness::{
    node_json, orient_text, plan_tail, setup, structured_action, text_action, tool_action,
};
use common::{build_client, test_assignment, MockServer};
use serde_json::{json, Value};
use session::ollama::llm::TokenSinks;
use session::pha::r#loop::run_session;
use session::pha::{LoopResult, PhaseStateMachine};
use tools::ToolContext;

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

#[tokio::test]
async fn tui_live_producer_stream_full_session() {
    let mut h = setup("live1", "fix the alpha helper", None).await;
    // Fresh-run placeholder budget: EXECUTE entry must adopt the
    // plan budget (15,000) over u32::MAX.
    h.budget = common::test_budget(u32::MAX);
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
    let mut actions = vec![
        text_action(&orient_text(&[&alpha], &[&alpha_test], "Simple")),
        structured_action(&plan),
        tool_action(
            "edit_file",
            json!({
                "path": "src/lib.rs",
                "old_text": "pub fn alpha() -> i32 { 1 }",
                "new_text": "pub fn alpha() -> i32 {\n    // 3.9 live-tuned behavior\n    1\n}",
            }),
        ),
        tool_action("run_tests", json!({"targets": ["alpha_is_one"]})),
        text_action("node done"),
        tool_action("task_complete", json!({"summary": "execute done"})),
    ];
    actions.extend(plan_tail());

    // Channel-backed tracer mirroring the CLI interactive wiring.
    let (state_tx, state_rx) = mpsc::channel::<StateUpdate>();
    let tracer_conn = agent_core::db::open(&h.fx.db_path).unwrap();
    let tracer = Arc::new(Tracer::new(
        tracer_conn,
        h.fx.session_id,
        None,
        Some(state_tx),
        Arc::new(AtomicU32::new(1)),
    ));
    tracer.set_phase_maxes([
        u32::from(h.config.phases.orient_max_turns),
        u32::from(h.config.phases.plan_max_turns),
        u32::from(h.config.phases.execute_max_turns),
        u32::from(h.config.phases.verify_max_turns),
    ]);
    let assignment = test_assignment();
    let mut state = PhaseStateMachine::new(
        h.fx.session_id,
        "fix the alpha helper".to_string(),
        &h.config.phases,
        &assignment,
        Arc::clone(&tracer),
    );
    let ctx = ToolContext {
        session_id: h.fx.session_id,
        project_root: h.fx.dir.clone(),
        tracer: Arc::clone(&tracer),
        turn: Arc::new(AtomicU32::new(1)),
    };
    let mock = MockServer::spawn(actions).await;
    let client = build_client(
        mock.addr(),
        "0.17.3",
        &h.config,
        Arc::clone(&h.budget),
        Arc::clone(&tracer),
        TokenSinks::default(),
    );

    let result = run_session(
        &mut state,
        &h.conn,
        &client,
        &h.dispatcher,
        &ctx,
        &h.budget,
        &h.params,
    )
    .await;
    assert_eq!(result, LoopResult::TaskComplete);

    // Mimic run.rs: SessionEnded recorded exactly once at the end.
    tracer
        .record(TraceEvent::SessionEnded {
            final_status: SessionStatus::Completed,
            verdict: CompletionVerdict::Complete,
            total_tokens: 0,
            total_turns: state.turn_counters.total(),
            wall_time_seconds: 1,
            nodes_completed: 1,
            nodes_total: 1,
        })
        .unwrap();

    let mut updates: Vec<StateUpdate> = Vec::new();
    while let Ok(update) = state_rx.try_recv() {
        updates.push(update);
    }
    assert!(!updates.is_empty(), "expected live state updates");

    // Turns totals strictly increase from 1.
    let totals: Vec<u32> = updates
        .iter()
        .filter_map(|u| match u {
            StateUpdate::Turns { total, .. } => Some(*total),
            _ => None,
        })
        .collect();
    assert!(totals.contains(&1), "first turn missing: {totals:?}");
    assert!(
        totals.windows(2).all(|w| w[1] > w[0]),
        "turn totals must increase: {totals:?}"
    );

    // TokensConsumed: positive usage, and the plan budget (15,000)
    // adopted at EXECUTE entry replaces the 100,000 placeholder.
    assert!(
        updates.iter().any(|u| matches!(
            u,
            StateUpdate::TokensConsumed { used, .. } if *used > 0
        )),
        "positive TokensConsumed missing"
    );
    assert!(
        updates
            .iter()
            .any(|u| matches!(u, StateUpdate::TokensConsumed { total: 15_000, .. })),
        "adopted plan budget missing"
    );

    // Model-call lifecycle flags fire.
    assert!(updates
        .iter()
        .any(|u| matches!(u, StateUpdate::ModelCallStarted { .. })));
    assert!(updates
        .iter()
        .any(|u| matches!(u, StateUpdate::ModelCallCompleted { .. })));

    // Phase transitions Plan then Execute.
    let phases: Vec<Phase> = updates
        .iter()
        .filter_map(|u| match u {
            StateUpdate::PhaseChanged(phase) => Some(*phase),
            _ => None,
        })
        .collect();
    assert!(
        phases.contains(&Phase::Plan),
        "plan phase missing: {phases:?}"
    );
    assert!(
        phases.contains(&Phase::Execute),
        "execute phase missing: {phases:?}"
    );

    // TDG progress: entry announcement with a current node, and a
    // post-detector update with the completed node name.
    assert!(
        updates.iter().any(|u| matches!(
            u,
            StateUpdate::TdgProgress {
                current: Some(_),
                ..
            }
        )),
        "EXECUTE-entry TdgProgress missing"
    );
    assert!(
        updates.iter().any(|u| matches!(
            u,
            StateUpdate::TdgProgress { completed_names, .. }
                if completed_names.iter().any(|n| n == &alpha)
        )),
        "completed node {alpha} missing from TdgProgress"
    );

    // SessionComplete is the final update.
    assert!(
        matches!(
            updates.last(),
            Some(StateUpdate::SessionComplete {
                status: SessionStatus::Completed,
                ..
            })
        ),
        "final update should be SessionComplete"
    );
}
