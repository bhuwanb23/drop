#![allow(clippy::unwrap_used, clippy::panic, clippy::expect_used)]
//! Guide tests 1–5 for the tool dispatch registry (sub-phase 3.3):
//! real-registry completeness, Stage-0 not-found + did-you-mean,
//! camelCase alias resolution, phase violations, and the
//! authorization matrix spot-checks against schemas.rs truth.

mod common;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use agent_core::db;
use agent_core::types::{Phase, SessionId};
use common::test_tracer;
use knowledge::gcd::{GcdBudgets, GcdLayer};
use knowledge::hybrid::HybridSearcher;
use knowledge::readcache::ReadCache;
use serde_json::{json, Value};
use session::ollama::llm::ParsedToolCall;
use session::toolcall::dispatch::{Dispatcher, ToolCallOutcome};
use session::toolcall::inject::serialize_outcome_value;
use session::toolcall::registry::Stage0Result;
use session::toolcall::schemas::ALL_TOOL_NAMES;
use session::toolcall::tools::{real_registry, ToolServices};
use session::toolcall::ToolRegistry;
use tools::ToolContext;
use uuid::Uuid;

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "agent-registry-{tag}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(dir.join(".git")).unwrap();
    dir
}

/// Real services over an empty temp project (no index needed for
/// registry-level tests).
fn minimal_services(dir: &Path) -> ToolServices {
    let (conn, _path) = db::open_project(dir).unwrap();
    let conn = Arc::new(Mutex::new(conn));
    let session_id = SessionId::new();
    let cache = {
        let guard = conn.lock().unwrap();
        Arc::new(ReadCache::new(&guard, &session_id.to_string(), dir).unwrap())
    };
    let budgets = GcdBudgets::from_config(&agent_core::config::KnowledgeConfig::default());
    let gcd = Arc::new(GcdLayer::new(
        dir.to_path_buf(),
        Some(Arc::clone(&cache)),
        budgets.clone_fields(),
    ));
    ToolServices {
        conn,
        gcd,
        read_cache: cache,
        searcher: Arc::new(HybridSearcher::new(None, None, 60, true)),
        file_max_tokens: budgets.file,
        preflight_gate: session::pha::sim::PreflightGate::disabled(),
    }
}

trait CloneFields {
    fn clone_fields(&self) -> GcdBudgets;
}

impl CloneFields for GcdBudgets {
    fn clone_fields(&self) -> GcdBudgets {
        GcdBudgets {
            signature: self.signature,
            body: self.body,
            file: self.file,
            slot: self.slot,
        }
    }
}

fn parsed_call(name: &str, arguments: Value) -> ParsedToolCall {
    ParsedToolCall {
        call_id: Uuid::new_v4(),
        tool_name: name.to_string(),
        raw_arguments_json: arguments.to_string(),
        arguments,
    }
}

fn ctx(tracer: &Arc<agent_core::trace::Tracer>, dir: &Path) -> ToolContext {
    ToolContext {
        session_id: SessionId::new(),
        project_root: dir.to_path_buf(),
        tracer: Arc::clone(tracer),
        turn: Arc::new(std::sync::atomic::AtomicU32::new(1)),
    }
}

#[test]
fn t1_real_registry_registers_all_sixteen_tools() {
    let dir = temp_dir("t1");
    let registry = real_registry(minimal_services(&dir));
    assert_eq!(registry.len(), 16);
    let mut expected: Vec<String> = ALL_TOOL_NAMES.iter().map(|s| s.to_string()).collect();
    expected.sort();
    assert_eq!(registry.names(), expected);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
#[should_panic(expected = "Duplicate tool name")]
fn t1_duplicate_registration_panics() {
    let dir = temp_dir("t1dup");
    let source = real_registry(minimal_services(&dir));
    let mut registry = ToolRegistry::new();
    registry.register(source.get("search_code").unwrap());
    registry.register(source.get("search_code").unwrap());
}

#[test]
fn t2_unknown_tool_is_stage0_not_found_with_suggestion() {
    let dir = temp_dir("t2");
    let registry = real_registry(minimal_services(&dir));
    match registry.stage0_check("nonexistent_tool", Phase::Execute) {
        Stage0Result::ToolNotFound { name, .. } => assert_eq!(name, "nonexistent_tool"),
        other => panic!("expected ToolNotFound, got {other:?}"),
    }
    match registry.stage0_check("search_cod", Phase::Execute) {
        Stage0Result::ToolNotFound {
            did_you_mean: Some(suggestion),
            ..
        } => assert_eq!(suggestion, "search_code"),
        other => panic!("expected did-you-mean search_code, got {other:?}"),
    }
    let tracer = test_tracer();
    let dispatcher = Dispatcher::with_defaults(registry, Arc::clone(&tracer), false);
    let call = parsed_call("nonexistent_tool", json!({}));
    let outcome = dispatcher.dispatch(&call, Phase::Execute, 1, &ctx(&tracer, &dir));
    match &outcome {
        ToolCallOutcome::ToolNotFound {
            available,
            current_phase,
            ..
        } => {
            assert!(available.iter().any(|t| t == "search_code"));
            assert_eq!(*current_phase, Phase::Execute);
        }
        other => panic!("expected ToolNotFound outcome, got {other:?}"),
    }
    let injected = serialize_outcome_value(&call, &outcome, Phase::Execute);
    assert_eq!(injected["error_type"], "tool_not_found");
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn t3_camelcase_aliases_resolve_to_canonical() {
    let dir = temp_dir("t3");
    let registry = real_registry(minimal_services(&dir));
    let aliases: [(&str, &str); 16] = [
        ("searchCode", "search_code"),
        ("getEntity", "get_entity"),
        ("getFile", "get_file"),
        ("getCallers", "get_callers"),
        ("getDependencies", "get_dependencies"),
        ("getSchema", "get_schema"),
        ("listFiles", "list_files"),
        ("runCommand", "run_command"),
        ("editFile", "edit_file"),
        ("createFile", "create_file"),
        ("runTests", "run_tests"),
        ("gitStatus", "git_status"),
        ("gitDiff", "git_diff"),
        ("gitCommit", "git_commit"),
        ("installPackage", "install_package"),
        ("taskComplete", "task_complete"),
    ];
    for (alias, canonical) in aliases {
        match registry.stage0_check(alias, Phase::Execute) {
            Stage0Result::Authorized { canonical: got } => assert_eq!(got, canonical, "{alias}"),
            other => panic!("{alias}: expected Authorized({canonical}), got {other:?}"),
        }
    }
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn t4_phase_violation_lists_authorized_phases_and_available() {
    let dir = temp_dir("t4");
    let registry = real_registry(minimal_services(&dir));
    match registry.stage0_check("edit_file", Phase::Orient) {
        Stage0Result::PhaseViolation {
            tool_name,
            current_phase,
            authorized_phases,
        } => {
            assert_eq!(tool_name, "edit_file");
            assert_eq!(current_phase, Phase::Orient);
            assert_eq!(authorized_phases, vec![Phase::Execute]);
        }
        other => panic!("expected PhaseViolation, got {other:?}"),
    }
    let tracer = test_tracer();
    let dispatcher = Dispatcher::with_defaults(registry, Arc::clone(&tracer), false);
    let call = parsed_call(
        "edit_file",
        json!({"path": "a.rs", "old_text": "a", "new_text": "b"}),
    );
    let outcome = dispatcher.dispatch(&call, Phase::Orient, 1, &ctx(&tracer, &dir));
    match &outcome {
        ToolCallOutcome::PhaseViolation {
            available,
            authorized_phases,
        } => {
            assert_eq!(available.len(), 7);
            assert!(available.iter().any(|t| t == "search_code"));
            assert!(!available.iter().any(|t| t == "edit_file"));
            assert_eq!(*authorized_phases, vec![Phase::Execute]);
        }
        other => panic!("expected PhaseViolation outcome, got {other:?}"),
    }
    let injected = serialize_outcome_value(&call, &outcome, Phase::Orient);
    assert_eq!(injected["error_type"], "phase_violation");
    assert!(
        injected["message"]
            .as_str()
            .unwrap_or_default()
            .contains("ORIENT"),
        "message should name the phase: {injected}"
    );
    assert_eq!(
        injected["available_in_this_phase"].as_array().map(Vec::len),
        Some(7)
    );
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn t5_authorization_matrix_spot_checks() {
    let dir = temp_dir("t5");
    let registry = real_registry(minimal_services(&dir));
    let authorized = |tool: &str, phase: Phase| {
        matches!(
            registry.stage0_check(tool, phase),
            Stage0Result::Authorized { .. }
        )
    };
    // task_complete: Execute + Verify only.
    assert!(authorized("task_complete", Phase::Execute));
    assert!(authorized("task_complete", Phase::Verify));
    assert!(!authorized("task_complete", Phase::Orient));
    assert!(!authorized("task_complete", Phase::Plan));
    // edit_file: Execute only.
    assert!(authorized("edit_file", Phase::Execute));
    assert!(!authorized("edit_file", Phase::Orient));
    assert!(!authorized("edit_file", Phase::Verify));
    // search_code: read phases, not Verify (catalog truth).
    assert!(authorized("search_code", Phase::Orient));
    assert!(authorized("search_code", Phase::Execute));
    assert!(!authorized("search_code", Phase::Verify));
    // get_entity: every phase.
    for phase in [Phase::Orient, Phase::Plan, Phase::Execute, Phase::Verify] {
        assert!(authorized("get_entity", phase), "get_entity in {phase}");
    }
    // run_tests: Execute + Verify.
    assert!(authorized("run_tests", Phase::Execute));
    assert!(authorized("run_tests", Phase::Verify));
    assert!(!authorized("run_tests", Phase::Orient));
    // get_file: Verify per catalog (guide says get_callers — catalog wins).
    assert!(authorized("get_file", Phase::Verify));
    std::fs::remove_dir_all(&dir).ok();
}
