#![allow(clippy::unwrap_used, clippy::panic, clippy::expect_used)]
//! Guide tests 11 and 13 (sub-phase 3.3): run_tests over a mini
//! cargo project, and the three-case MVP DDE gate through the
//! real dispatcher. Both spawn nested `cargo test` builds in
//! temp dirs (slow by design; target dirs die with the fixture).

mod common;

use std::sync::Arc;

use agent_core::types::Phase;
use common::tool_fixture::*;
use serde_json::json;
use session::toolcall::dispatch::{ToolCallOutcome, UnmetCriterion};
use session::toolcall::tools::real_registry;
use tools::Tool;

fn unmet_names(unmet: &[UnmetCriterion]) -> Vec<&str> {
    unmet.iter().map(|u| u.criterion.as_str()).collect()
}

#[test]
fn t11_run_tests_cargo_parses_counts_and_results() {
    let fx = fixture(
        "t11",
        false,
        &[
            (
                "Cargo.toml",
                "[package]\nname = \"mini\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
            ),
            (
                "src/lib.rs",
                "pub fn one() -> i32 { 1 }\n\n#[cfg(test)]\nmod tests {\n    #[test]\n    fn passing_one() { assert_eq!(super::one(), 1); }\n    #[test]\n    fn failing_one() { assert_eq!(super::one(), 2); }\n}\n",
            ),
        ],
    );
    let run_tests = real_registry(fx.services.clone()).get("run_tests").unwrap();
    let output = run_tests.execute(&json!({}), &fx.ctx).unwrap();
    let value = content_json(&output);
    assert_eq!(value["pass_count"], 1, "value: {value}");
    assert_eq!(value["fail_count"], 1, "value: {value}");
    let results = value["results"].as_array().unwrap();
    assert!(
        results.iter().any(|r| r["name"]
            .as_str()
            .unwrap_or_default()
            .contains("passing_one")
            && r["status"] == "passed"),
        "results: {results:?}"
    );
    assert!(
        results.iter().any(|r| r["name"]
            .as_str()
            .unwrap_or_default()
            .contains("failing_one")
            && r["status"] == "failed"),
        "results: {results:?}"
    );
    assert!(value["duration_ms"].as_u64().unwrap_or(0) > 0);
    fx.cleanup();
}

#[test]
fn t13_dde_gate_three_cases() {
    let fx = fixture("t13", true, &INDEXED_FILES);
    let dispatcher = fx.dispatcher();

    // Case A: no edits, no tests → both criteria unmet.
    let call = parsed_call("task_complete", json!({"summary": "done"}));
    let outcome = dispatcher.dispatch(&call, Phase::Execute, 1, &fx.ctx);
    let ToolCallOutcome::Rejected { unmet } = outcome else {
        panic!("case A: expected Rejected, got {outcome:?}");
    };
    let names = unmet_names(&unmet);
    assert!(names.contains(&"ENTITY_EDITED"), "case A unmet: {names:?}");
    assert!(names.contains(&"TESTS_PASS"), "case A unmet: {names:?}");

    // The tool verdict JSON must agree with the gate.
    let task_complete = real_registry(fx.services.clone())
        .get("task_complete")
        .unwrap();
    let output = task_complete
        .execute(&json!({"summary": "done"}), &fx.ctx)
        .unwrap();
    let value = content_json(&output);
    assert_eq!(value["accepted"], false);
    assert_eq!(value["verdict"], "Blocked");
    let missing: Vec<&str> = value["missing_criteria"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|v| v.as_str())
        .collect();
    assert!(missing.contains(&"ENTITY_EDITED"), "missing: {missing:?}");
    assert!(missing.contains(&"TESTS_PASS"), "missing: {missing:?}");

    // Case B: an edit (comment only, so the suite still passes)
    // clears ENTITY_EDITED; TESTS_PASS remains.
    let edit = parsed_call(
        "edit_file",
        json!({
            "path": "src/lib.rs",
            "old_text": "/// Alpha helper docs.",
            "new_text": "/// Alpha helper docs (updated).",
        }),
    );
    let outcome = dispatcher.dispatch(&edit, Phase::Execute, 2, &fx.ctx);
    assert!(
        matches!(outcome, ToolCallOutcome::Success(_)),
        "edit: {outcome:?}"
    );
    let call = parsed_call("task_complete", json!({"summary": "done"}));
    let outcome = dispatcher.dispatch(&call, Phase::Execute, 3, &fx.ctx);
    let ToolCallOutcome::Rejected { unmet } = outcome else {
        panic!("case B: expected Rejected, got {outcome:?}");
    };
    assert_eq!(unmet_names(&unmet), vec!["TESTS_PASS"]);

    // Case C: passing run_tests clears the last criterion.
    let tests = parsed_call("run_tests", json!({}));
    let outcome = dispatcher.dispatch(&tests, Phase::Execute, 4, &fx.ctx);
    let ToolCallOutcome::Success(output) = outcome else {
        panic!("run_tests: expected Success, got {outcome:?}");
    };
    let value = content_json(&output);
    assert_eq!(value["fail_count"], 0, "run_tests value: {value}");

    let call = parsed_call("task_complete", json!({"summary": "all done"}));
    let outcome = dispatcher.dispatch(&call, Phase::Execute, 5, &fx.ctx);
    let ToolCallOutcome::Success(output) = outcome else {
        panic!("case C: expected Success, got {outcome:?}");
    };
    let value = content_json(&output);
    assert_eq!(value["accepted"], true, "verdict: {value}");
    assert_eq!(value["verdict"], "Complete");
    fx.cleanup();
}

#[test]
fn tool_handle_keeps_registry_alive_smoke() {
    // Cheap sanity: a tool Arc from a dropped registry still runs
    // (services are Arc-shared).
    let fx = fixture("smoke", false, &INDEXED_FILES);
    let handle: Arc<dyn Tool> = real_registry(fx.services.clone())
        .get("list_files")
        .unwrap();
    let output = handle.execute(&json!({}), &fx.ctx).unwrap();
    let value = content_json(&output);
    assert!(value["files"].as_array().is_some(), "list_files: {value}");
    fx.cleanup();
}
