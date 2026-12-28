#![allow(clippy::unwrap_used, clippy::panic, clippy::expect_used)]
//! Sub-phase 3.4 ORIENT unit tests T2–T5, T9, T12, T15: extractor
//! strategies/quality and hint computation against the indexed
//! fixture graph (loop-level tests live in orient_tests.rs).

mod common;

use std::path::PathBuf;

use agent_core::db;
use agent_core::types::{ExtractionStrategy, Phase, RiskFlagType, SessionId};
use common::tool_fixture::{
    content_json, entity_pair, fenced_plan, fixture, parsed_call, INDEXED_FILES,
};
use serde_json::{json, Value};
use session::pha::extract::{extract_task_plan, quality_score, validate_plan};
use session::pha::orient::{accumulated_section, compute_hints};
use session::pha::state::{EntitySummary, OrientPhaseState};
use session::toolcall::dispatch::ToolCallOutcome;

/// T2 — S1 fenced JSON tags JsonBlock and scores > 0.8 when both
/// entities resolve on the populated graph.
#[test]
fn t2_s1_tagged_high_quality() {
    let fx = fixture("t2", true, &INDEXED_FILES);
    let conn = fx.services.conn.lock().unwrap();
    let (alpha, alpha_test) = entity_pair(&conn, "alpha");
    let text = fenced_plan(&[&alpha], &[&alpha_test], "Simple");
    let outcome = extract_task_plan(&text, fx.session_id, "add a helper", &conn);
    assert_eq!(outcome.strategy, ExtractionStrategy::JsonBlock);
    assert_eq!(outcome.plan.target_entities, vec![alpha]);
    let quality = quality_score(&conn, &outcome.plan, outcome.strategy);
    assert!(quality > 0.8, "quality {quality}");
    fx.cleanup();
}

/// T3 — S1 repair pass fixes trailing commas inside the fence.
#[test]
fn t3_s1_trailing_comma_repair() {
    let fx = fixture("t3", true, &INDEXED_FILES);
    let conn = fx.services.conn.lock().unwrap();
    let (alpha, _) = entity_pair(&conn, "alpha");
    let text = format!(
        "```json\n{{\"target_entities\": [\"{alpha}\",], \
         \"dependency_entities\": [], \"test_coverage\": [], \
         \"risk_flags\": [], \"estimated_complexity\": \"Simple\",}}\n```"
    );
    let outcome = extract_task_plan(&text, fx.session_id, "add a helper", &conn);
    assert_eq!(outcome.strategy, ExtractionStrategy::JsonBlock);
    assert_eq!(outcome.plan.target_entities, vec![alpha]);
    fx.cleanup();
}

/// T4 — S2 bare inline JSON (no fence) tags InlineJson.
#[test]
fn t4_s2_inline_json() {
    let fx = fixture("t4", true, &INDEXED_FILES);
    let conn = fx.services.conn.lock().unwrap();
    let (alpha, alpha_test) = entity_pair(&conn, "alpha");
    let text = json!({
        "target_entities": [alpha],
        "dependency_entities": [],
        "test_coverage": [alpha_test],
        "risk_flags": [],
        "estimated_complexity": "Simple",
    })
    .to_string();
    let outcome = extract_task_plan(&text, fx.session_id, "add a helper", &conn);
    assert_eq!(outcome.strategy, ExtractionStrategy::InlineJson);
    assert_eq!(outcome.plan.target_entities, vec![alpha]);
    fx.cleanup();
}

/// T5 — S3 heuristic: backtick entity mention resolves against
/// the graph; strategy drags quality below the S1 band.
#[test]
fn t5_s3_heuristic_backtick() {
    let fx = fixture("t5", true, &INDEXED_FILES);
    let conn = fx.services.conn.lock().unwrap();
    let (alpha, _) = entity_pair(&conn, "alpha");
    let text = format!("The relevant code is `{alpha}` and its callers.");
    let outcome = extract_task_plan(&text, fx.session_id, "inspect alpha", &conn);
    assert_eq!(outcome.strategy, ExtractionStrategy::Heuristic);
    assert!(
        outcome.plan.target_entities.contains(&alpha),
        "resolved backtick entity: {:?}",
        outcome.plan.target_entities
    );
    let quality = quality_score(&conn, &outcome.plan, outcome.strategy);
    assert!(quality < 0.85, "heuristic quality {quality}");
    fx.cleanup();
}

/// T9 — hints/section contain exactly the accumulated names.
#[test]
fn t9_hints_exactly_accumulated() {
    let mut state = OrientPhaseState::default();
    assert!(accumulated_section(&state).is_empty());
    assert!(compute_hints(&state, 1, 4).accumulated_entities.is_empty());
    state.found_entities.push(EntitySummary {
        qualified_name: "crate::alpha".to_string(),
        ..EntitySummary::default()
    });
    state.found_entities.push(EntitySummary {
        qualified_name: "crate::beta".to_string(),
        ..EntitySummary::default()
    });
    let section = accumulated_section(&state);
    assert!(section.contains("Previously found:"));
    assert!(section.contains("crate::alpha"));
    assert!(section.contains("crate::beta"));
    let hints = compute_hints(&state, 2, 4);
    assert_eq!(hints.accumulated_entities.len(), 2);
    assert!(hints
        .accumulated_entities
        .iter()
        .any(|e| e == "crate::alpha"));
    assert!(hints
        .accumulated_entities
        .iter()
        .any(|e| e == "crate::beta"));
    assert_eq!(hints.turn_number, 2);
    assert!(!hints.is_final_turn);
}

/// T12 — hallucinated entity: confidence drops and validation
/// flags EntityNotFound without failing extraction.
#[test]
fn t12_hallucinated_entity_flagged() {
    let fx = fixture("t12", true, &INDEXED_FILES);
    let conn = fx.services.conn.lock().unwrap();
    let text = fenced_plan(&["auth::nonexistent::function"], &[], "Simple");
    let mut outcome = extract_task_plan(&text, fx.session_id, "inspect auth", &conn);
    validate_plan(&conn, &mut outcome.plan);
    assert!(outcome
        .plan
        .risk_flags
        .iter()
        .any(|flag| flag.flag_type == RiskFlagType::EntityNotFound));
    let quality = quality_score(&conn, &outcome.plan, outcome.strategy);
    assert!(quality < 0.6, "hallucinated quality {quality}");
    fx.cleanup();
}

/// T15 — deterministic fixture: a `record` entity with ≥2 callers
/// resolves through get_callers and the S3 heuristic. The
/// own-workspace variant runs only when AGENT_OWN_CODEBASE_SMOKE=1
/// (AGENT_SMOKE_ROOT/.agent/agent.db must already be indexed).
#[test]
fn t15_deterministic_and_gated_smoke() {
    const FILES: [(&str, &str); 2] = [
        (
            "Cargo.toml",
            "[package]\nname = \"fixture\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
        ),
        (
            "src/lib.rs",
            "pub fn record() -> i32 { 1 }\n\
             pub fn caller_a() -> i32 { record() }\n\
             pub fn caller_b() -> i32 { record() + 1 }\n\n\
             #[cfg(test)]\nmod tests {\n    #[test]\n    fn record_works() {\n        assert_eq!(super::record(), 1);\n    }\n}\n",
        ),
    ];
    let fx = fixture("t15", true, &FILES);
    let (record, _) = {
        let conn = fx.services.conn.lock().unwrap();
        entity_pair(&conn, "record")
    };
    let call = parsed_call("get_callers", json!({"entity": record}));
    let outcome = fx.dispatcher().dispatch(&call, Phase::Orient, 1, &fx.ctx);
    let value = match &outcome {
        ToolCallOutcome::Success(output) => content_json(output),
        other => panic!("get_callers dispatch failed: {other:?}"),
    };
    let callers = value
        .pointer("/callers")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    assert!(callers.len() >= 2, "record callers: {value}");
    let conn = fx.services.conn.lock().unwrap();
    let text = format!("Updates flow through `{record}` whenever anything changes.");
    let extracted = extract_task_plan(&text, fx.session_id, "trace record flow", &conn);
    assert!(extracted.plan.target_entities.contains(&record));
    drop(conn);
    fx.cleanup();

    if std::env::var("AGENT_OWN_CODEBASE_SMOKE").as_deref() == Ok("1") {
        let root = std::env::var("AGENT_SMOKE_ROOT").unwrap_or_else(|_| ".".to_string());
        let db_path: PathBuf = PathBuf::from(&root).join(db::DEFAULT_DB_REL_PATH);
        if db_path.exists() {
            let conn = db::open(&db_path).unwrap();
            let entities: i64 = conn
                .query_row("SELECT COUNT(*) FROM code_entities", [], |row| row.get(0))
                .unwrap();
            assert!(entities > 0, "own-workspace graph populated");
            let any: String = conn
                .query_row(
                    "SELECT qualified_name FROM code_entities LIMIT 1",
                    [],
                    |row| row.get(0),
                )
                .unwrap();
            let text = format!("Mentions `{any}` in passing.");
            let outcome = extract_task_plan(&text, SessionId::new(), "smoke", &conn);
            assert_eq!(outcome.strategy, ExtractionStrategy::Heuristic);
        }
    }
}
