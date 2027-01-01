#![allow(clippy::unwrap_used, clippy::panic, clippy::expect_used)]
//! Sub-phase 4.1 SIM trace/log emission tests (guide T11–T14 plus
//! the v26 CHECK-constraint regression): one aggregate
//! SIM_RUN_COMPLETED row per run; per-layer entries visible only
//! for non-Pass verdicts.

mod common;

use std::sync::mpsc;
use std::sync::Arc;

use agent_core::trace::{LogEntry, LogTag};
use common::sim_support::{drain_logs, make_runner, mem_tracer, pass_specs, spec, CtxFixture};
use common::tool_fixture::fixture;
use serde_json::Value;
use session::pha::sim::types::{CheckResult, SIMAction, SimOutcome};
use session::pha::sim::SIMRunner;

// ---------- v26 regression: aggregate event persists ----------

#[test]
fn sim_aggregate_event_records_ok() {
    // Regression: SIM_RUN_COMPLETED must pass the action_trace CHECK
    // constraint (schema v26).
    let tracer = mem_tracer(None);
    let event = agent_core::trace::TraceEvent::SimRunCompleted {
        layer_results: vec![agent_core::trace::SimLayerTrace {
            layer: 1,
            name: "TECCS".to_string(),
            verdict: "PASS".to_string(),
            message: None,
            action_taken: None,
            duration_ms: 0,
            attribution: None,
            retry_count_this_node: None,
            retry_count_this_session: None,
            escalation_target_tier: None,
        }],
        overall: "Proceed".to_string(),
        total_duration_ms: 1,
        budget_exceeded: false,
        context_modifications_count: 0,
        pevg_score: None,
    };
    let r = tracer.record(event);
    assert!(r.is_ok(), "record result: {r:?}");
}

// ---------- T11: aggregate trace row ----------

#[test]
fn sim_t11_aggregate_trace_row() {
    let fx = fixture("sim11", false, &[]);
    let fctx = CtxFixture::new();
    let runner = SIMRunner::with_stubs(
        Arc::clone(&fx.tracer),
        100,
        3,
        session::pha::sim::pevg::PevgConfig::default(),
        session::pha::sim::TeccsConfig::default(),
        session::pha::sim::RetryPolicy::default(),
        session::pha::sim::PlanAnchorConfig::default(),
        session::pha::sim::MlldConfig::default(),
        session::pha::sim::PreflightConfig::default(),
    );
    // Cooldown ctx: keep TECCS's interval trigger from firing.
    let mut ctx = fctx.ctx();
    ctx.last_checkpoint_turn = 3;
    let verdict = runner.run(&ctx);
    assert_eq!(verdict.overall, SimOutcome::Proceed);
    let conn = fx.services.conn.lock().unwrap();
    let (count, payload): (i64, String) = conn
        .query_row(
            "SELECT COUNT(*), COALESCE(MAX(payload), '') FROM action_trace \
             WHERE action_type = 'SIM_RUN_COMPLETED' AND session_id = ?1",
            rusqlite::params![fx.session_id.to_string()],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!(count, 1, "one aggregate row per run");
    let value: Value = serde_json::from_str(&payload).unwrap();
    let body = value.get("SimRunCompleted").unwrap_or(&value);
    assert_eq!(body["overall"], "Proceed");
    let layers = body["layer_results"].as_array().unwrap();
    assert_eq!(layers.len(), 7);
    // 4.5: real Layer 3 Skips (NotApplicable) on the node-less
    // fixture; all other layers Pass.
    assert!(layers
        .iter()
        .enumerate()
        .all(|(i, l)| l["verdict"] == "PASS" || (i == 2 && l["verdict"] == "SKIPPED_NA")));
    fx.cleanup();
}

// ---------- T12: Warn log visible ----------

#[test]
fn sim_t12_warn_log_visible() {
    let fx = CtxFixture::new();
    let (tx, rx) = mpsc::channel::<LogEntry>();
    let mut specs = pass_specs();
    specs[2] = spec(CheckResult::Warn {
        message: "anchor stale".to_string(),
        action_taken: SIMAction::InjectedCorrectionHint("hint-x".to_string()),
    });
    let (runner, _) = make_runner(mem_tracer(Some(tx)), 100, specs);
    let _ = runner.run(&fx.ctx());
    let entries = drain_logs(&rx);
    let warn = entries
        .iter()
        .find(|e| e.message.contains("PlanAnchor") && e.message.contains("WARN"))
        .expect("per-layer Warn entry");
    assert_eq!(warn.tag, LogTag::Sim);
    assert!(!warn.verbose_only, "Warn entry visible in normal UI");
    assert!(warn.message.contains("anchor stale"));
}

// ---------- T13: Block log uses Warn tag ----------

#[test]
fn sim_t13_block_log_warn_tag() {
    let fx = CtxFixture::new();
    let (tx, rx) = mpsc::channel::<LogEntry>();
    let mut specs = pass_specs();
    specs[3] = spec(CheckResult::Block {
        reason: "drift detected".to_string(),
        instruction: Some("stop".to_string()),
    });
    let (runner, _) = make_runner(mem_tracer(Some(tx)), 100, specs);
    let _ = runner.run(&fx.ctx());
    let entries = drain_logs(&rx);
    let block = entries
        .iter()
        .find(|e| e.message.contains("MLLD"))
        .expect("per-layer Block entry");
    assert_eq!(block.tag, LogTag::Warn);
    assert!(!block.verbose_only);
    assert!(block.message.contains("drift detected"));
}

// ---------- T14: all-pass stays verbose-only ----------

#[test]
fn sim_t14_all_pass_logs_verbose_only() {
    let fx = CtxFixture::new();
    let (tx, rx) = mpsc::channel::<LogEntry>();
    let runner = SIMRunner::with_stubs(
        mem_tracer(Some(tx)),
        100,
        3,
        session::pha::sim::pevg::PevgConfig::default(),
        session::pha::sim::TeccsConfig::default(),
        session::pha::sim::RetryPolicy::default(),
        session::pha::sim::PlanAnchorConfig::default(),
        session::pha::sim::MlldConfig::default(),
        session::pha::sim::PreflightConfig::default(),
    );
    // Cooldown ctx: keep TECCS's interval trigger from firing.
    let mut ctx = fx.ctx();
    ctx.last_checkpoint_turn = 3;
    let _ = runner.run(&ctx);
    let entries = drain_logs(&rx);
    assert!(!entries.is_empty(), "aggregate entry exists (verbose)");
    assert!(
        entries.iter().all(|e| e.verbose_only),
        "all-pass turn emits no visible SIM entries: {:?}",
        entries.iter().map(|e| &e.message).collect::<Vec<_>>()
    );
}
