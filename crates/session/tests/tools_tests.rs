#![allow(clippy::unwrap_used, clippy::panic, clippy::expect_used)]
//! Guide tests 6–10, 12, 14–16 for the real tool implementations
//! (sub-phase 3.3) over indexed temp-project fixtures. The nested
//! cargo tests (11, 13) live in tools_cargo_tests.rs.

mod common;

use std::sync::Arc;

use agent_core::types::Phase;
use common::tool_fixture::*;
use serde_json::{json, Value};
use session::toolcall::dispatch::ToolCallOutcome;
use session::toolcall::tools::real_registry;
use sha2::{Digest, Sha256};
use tools::Tool;

fn tool(fx: &Fixture, name: &str) -> Arc<dyn Tool> {
    real_registry(fx.services.clone()).get(name).unwrap()
}

#[test]
fn t6_search_code_returns_ranked_results_with_rrf() {
    let fx = fixture("t6", true, &INDEXED_FILES);
    let output = tool(&fx, "search_code")
        .execute(&json!({"query": "alpha", "scope": "signatures"}), &fx.ctx)
        .unwrap();
    let value = content_json(&output);
    let results = value["results"].as_array().unwrap();
    assert!(!results.is_empty(), "expected hits: {value}");
    assert!(results.iter().any(|r| r["name"] == "alpha"));
    for result in results {
        let rrf = result["rrf_score"].as_f64().unwrap();
        assert!((0.0..=1.0).contains(&rrf), "rrf out of range: {rrf}");
    }
    fx.cleanup();
}

#[test]
fn t7_get_entity_signature_only_vs_include_body() {
    let fx = fixture("t7", true, &INDEXED_FILES);
    let get_entity = tool(&fx, "get_entity");
    let output = get_entity
        .execute(&json!({"name": "alpha"}), &fx.ctx)
        .unwrap();
    let value = content_json(&output);
    assert_eq!(value["name"], "alpha");
    assert!(
        value["signature"]
            .as_str()
            .unwrap_or_default()
            .contains("alpha"),
        "signature: {value}"
    );
    assert!(
        value["body"].is_null(),
        "no body without include_body: {value}"
    );

    let output = get_entity
        .execute(&json!({"name": "alpha", "include_body": true}), &fx.ctx)
        .unwrap();
    let value = content_json(&output);
    let body = value["body"]
        .as_str()
        .expect("body present with include_body");
    assert!(body.contains("1"), "body should carry the fn body: {body}");
    fx.cleanup();
}

#[test]
fn t8_get_entity_not_found_is_ok_error_json() {
    let fx = fixture("t8", true, &INDEXED_FILES);
    let output = tool(&fx, "get_entity")
        .execute(&json!({"name": "definitely_not_an_entity_xyz"}), &fx.ctx)
        .unwrap();
    let value = content_json(&output);
    assert_eq!(value["status"], "error");
    let suggestion = value["suggestion"].as_str().unwrap_or_default();
    assert!(suggestion.contains("search_code"), "suggestion: {value}");
    fx.cleanup();
}

#[test]
fn t9_edit_file_exact_match() {
    let fx = fixture("t9", false, &INDEXED_FILES);
    let output = tool(&fx, "edit_file")
        .execute(
            &json!({
                "path": "src/greet.rs",
                "old_text": "\"hello\"",
                "new_text": "\"hi\"",
            }),
            &fx.ctx,
        )
        .unwrap();
    let value = content_json(&output);
    assert_eq!(value["success"], true);
    assert_eq!(value["applied_stage"], "exact_match");
    let disk = std::fs::read_to_string(fx.dir.join("src/greet.rs")).unwrap();
    assert!(disk.contains("\"hi\""), "disk after edit: {disk}");
    assert!(!disk.contains("\"hello\""));
    fx.cleanup();
}

#[test]
fn t10_edit_file_fuzzy_trailing_whitespace() {
    let fx = fixture(
        "t10",
        false,
        &[("src/ws.rs", "pub fn value() -> i32 {\n    42   \n}\n")],
    );
    let output = tool(&fx, "edit_file")
        .execute(
            &json!({
                "path": "src/ws.rs",
                "old_text": "    42\n}",
                "new_text": "    43\n}",
            }),
            &fx.ctx,
        )
        .unwrap();
    let value = content_json(&output);
    assert_eq!(value["success"], true);
    assert_eq!(value["applied_stage"], "trailing_whitespace");
    let disk = std::fs::read_to_string(fx.dir.join("src/ws.rs")).unwrap();
    assert!(disk.contains("43"), "disk after fuzzy edit: {disk}");
    fx.cleanup();
}

#[test]
fn t12_run_command_deny_list_and_echo() {
    let fx = fixture("t12", false, &[("keep.txt", "keep")]);
    let run_command = tool(&fx, "run_command");
    let output = run_command
        .execute(&json!({"command": "rm -rf everything"}), &fx.ctx)
        .unwrap();
    let value = content_json(&output);
    assert_eq!(value["error_type"], "permission_denied");
    assert_eq!(
        std::fs::read_to_string(fx.dir.join("keep.txt")).unwrap(),
        "keep"
    );

    let output = run_command
        .execute(&json!({"command": "echo", "args": ["hello"]}), &fx.ctx)
        .unwrap();
    let value = content_json(&output);
    assert_eq!(value["exit_code"], 0);
    assert!(
        value["stdout"]
            .as_str()
            .unwrap_or_default()
            .contains("hello"),
        "stdout: {value}"
    );
    fx.cleanup();
}

fn trace_rows(fx: &Fixture, tool_name: &str) -> Vec<(String, Option<String>, Option<String>)> {
    let conn = agent_core::db::open(&fx.db_path).unwrap();
    let mut stmt = conn
        .prepare(
            "SELECT action_type, tool_call_id, evidence_hash FROM action_trace \
             WHERE session_id = ?1 AND tool_name = ?2 ORDER BY rowid",
        )
        .unwrap();
    let rows = stmt
        .query_map(
            rusqlite::params![fx.session_id.to_string(), tool_name],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, Option<String>>(1)?,
                    row.get::<_, Option<String>>(2)?,
                ))
            },
        )
        .unwrap();
    rows.collect::<Result<Vec<_>, _>>().unwrap()
}

#[test]
fn t14_evidence_hash_matches_content_and_trace_differs() {
    let fx = fixture("t14", true, &INDEXED_FILES);
    let dispatcher = fx.dispatcher();
    let call = parsed_call("search_code", json!({"query": "alpha"}));
    let outcome = dispatcher.dispatch(&call, Phase::Execute, 1, &fx.ctx);
    let ToolCallOutcome::Success(output) = outcome else {
        panic!("expected Success, got {outcome:?}");
    };
    assert_eq!(output.evidence_hash.len(), 64);
    let text = serde_json::to_string(&output.content.to_value()).unwrap();
    let expected = format!("{:x}", Sha256::digest(text.as_bytes()));
    assert_eq!(output.evidence_hash, expected);

    let rows = trace_rows(&fx, "search_code");
    let trace_hash = rows
        .iter()
        .find(|(action, _, _)| action == "TOOL_RESULT")
        .and_then(|(_, _, hash)| hash.clone())
        .expect("trace TOOL_RESULT row");
    // Documented deviation: the trace row hashes the canonical
    // envelope text, not the tool content — both are 64-hex but
    // they are not the same digest.
    assert_ne!(trace_hash, output.evidence_hash);
    fx.cleanup();
}

#[test]
fn t15_trace_pair_call_before_result_same_call_id() {
    let fx = fixture("t15", true, &INDEXED_FILES);
    let dispatcher = fx.dispatcher();
    let call = parsed_call("search_code", json!({"query": "alpha"}));
    let expected_id = call.call_id.to_string();
    let outcome = dispatcher.dispatch(&call, Phase::Execute, 1, &fx.ctx);
    assert!(
        matches!(outcome, ToolCallOutcome::Success(_)),
        "{outcome:?}"
    );

    let rows = trace_rows(&fx, "search_code");
    assert_eq!(rows.len(), 2, "rows: {rows:?}");
    assert_eq!(rows[0].0, "TOOL_CALL");
    assert_eq!(rows[1].0, "TOOL_RESULT");
    assert_eq!(rows[0].1.as_deref(), Some(expected_id.as_str()));
    assert_eq!(rows[1].1.as_deref(), Some(expected_id.as_str()));
    fx.cleanup();
}

#[test]
fn t16_dispatch_sequence_search_entity_edit() {
    let fx = fixture("t16", true, &INDEXED_FILES);
    let dispatcher = fx.dispatcher();
    let calls: Vec<(Value, &str)> = vec![
        (json!({"query": "alpha"}), "search_code"),
        (json!({"name": "alpha"}), "get_entity"),
        (
            json!({"path": "src/greet.rs", "old_text": "\"hello\"", "new_text": "\"hey\""}),
            "edit_file",
        ),
    ];
    let mut call_ids = Vec::new();
    for (index, (args, name)) in calls.iter().enumerate() {
        let call = parsed_call(name, args.clone());
        call_ids.push(call.call_id.to_string());
        let outcome = dispatcher.dispatch(&call, Phase::Execute, index as u32 + 1, &fx.ctx);
        assert!(
            matches!(outcome, ToolCallOutcome::Success(_)),
            "{name}: {outcome:?}"
        );
    }
    for name in ["search_code", "get_entity", "edit_file"] {
        let rows = trace_rows(&fx, name);
        assert_eq!(rows.len(), 2, "{name} rows: {rows:?}");
        assert_eq!(rows[0].0, "TOOL_CALL");
        assert_eq!(rows[1].0, "TOOL_RESULT");
    }
    let mut unique: Vec<&String> = call_ids.iter().collect();
    unique.sort();
    unique.dedup();
    assert_eq!(unique.len(), 3);
    let disk = std::fs::read_to_string(fx.dir.join("src/greet.rs")).unwrap();
    assert!(disk.contains("\"hey\""), "disk after sequence edit: {disk}");
    fx.cleanup();
}
