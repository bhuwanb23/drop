//! CompletionEvidence assembly + guarded session-completion
//! writer (sub-phase 3.7): builds the Phase 3 MVP evidence package
//! from the action trace, test results, and DDE outcomes (later-
//! phase fields carry explicit NotChecked markers), and writes it
//! exactly once per session.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use agent_core::types::{
    BardSummary, BudgetTracker, CompletionEvidence, CompletionVerdict, DdeCriteria,
    EditIntegrityResult, Severity, VerificationIntegrityResult, VfepFinding, VfepLayerResult,
    VfepResults, VfepStatus,
};
use chrono::Utc;
use rusqlite::Connection;
use uuid::Uuid;

use super::dde::{count_fuzzy_edits, count_successful_edits, failing_criteria, latest_tests};
use super::state::PhaseStateMachine;

fn layer(
    layer: u8,
    status: VfepStatus,
    tests_run: u32,
    tests_passed: u32,
    tests_failed: u32,
    findings: Vec<VfepFinding>,
) -> VfepLayerResult {
    VfepLayerResult {
        layer,
        status,
        tests_run,
        tests_passed,
        tests_failed,
        duration_ms: 0,
        findings,
    }
}

fn not_checked_layer(layer_num: u8) -> VfepLayerResult {
    layer(layer_num, VfepStatus::NotChecked, 0, 0, 0, Vec::new())
}

fn test_layer(layer_num: u8, conn: &Connection, state: &PhaseStateMachine) -> VfepLayerResult {
    let Some(latest) = latest_tests(conn, &state.session_id) else {
        return not_checked_layer(layer_num);
    };
    let passed_u32 = u32::try_from(latest.pass).unwrap_or(u32::MAX);
    let failed_u32 = u32::try_from(latest.fail).unwrap_or(u32::MAX);
    let status = if latest.fail == 0 && latest.pass > 0 {
        VfepStatus::Pass
    } else {
        VfepStatus::Fail
    };
    let findings = latest
        .failing_names
        .iter()
        .map(|name| VfepFinding {
            severity: Severity::Warning,
            layer: layer_num,
            description: format!("{name} failed"),
            location: None,
            test_id: Some(name.clone()),
            classification: None,
        })
        .collect();
    layer(
        layer_num,
        status,
        passed_u32.saturating_add(failed_u32),
        passed_u32,
        failed_u32,
        findings,
    )
}

fn total_edits(conn: &Connection, state: &PhaseStateMachine) -> u32 {
    conn.query_row(
        "SELECT COUNT(*) FROM action_trace WHERE session_id = ?1 \
         AND tool_name IN ('edit_file', 'create_file') AND action_type = 'TOOL_CALL'",
        rusqlite::params![state.session_id.to_string()],
        |row| row.get::<_, i64>(0),
    )
    .map_or(0, |n| u32::try_from(n.max(0)).unwrap_or(0))
}

fn wall_time_seconds(conn: &Connection, state: &PhaseStateMachine) -> u64 {
    let created: i64 = conn
        .query_row(
            "SELECT created_at FROM sessions WHERE session_id = ?1",
            rusqlite::params![state.session_id.to_string()],
            |row| row.get(0),
        )
        .unwrap_or_else(|_| Utc::now().timestamp());
    let elapsed = Utc::now().timestamp().saturating_sub(created);
    u64::try_from(elapsed.max(0)).unwrap_or(0)
}

/// Assemble the Phase 3 MVP CompletionEvidence for this session.
pub fn assemble_evidence(
    state: &PhaseStateMachine,
    conn: &Connection,
    budget: &Arc<Mutex<BudgetTracker>>,
    summary: String,
    entities_modified: Vec<String>,
    dde: &DdeCriteria,
    verdict: CompletionVerdict,
) -> CompletionEvidence {
    let latest = latest_tests(conn, &state.session_id);
    let l5 = if latest.as_ref().is_some_and(|r| r.from_verify) {
        test_layer(5, conn, state)
    } else {
        not_checked_layer(5)
    };
    let files_modified: Vec<PathBuf> = {
        let source = if state.execute_state.session_edited_files.is_empty() {
            &state.verify_state.edited_files
        } else {
            &state.execute_state.session_edited_files
        };
        source.iter().map(PathBuf::from).collect()
    };
    let tokens_used = match budget.lock() {
        Ok(tracker) => tracker.tokens_used,
        Err(poisoned) => poisoned.into_inner().tokens_used,
    };
    CompletionEvidence {
        task_id: Uuid::new_v4(),
        session_id: state.session_id,
        completed_at: Utc::now(),
        total_tokens_used: tokens_used,
        total_turns: state.turn_counters.total(),
        wall_time_seconds: wall_time_seconds(conn, state),
        dde_criteria: dde.clone(),
        vfep_results: VfepResults {
            l1_syntax_lint: not_checked_layer(1),
            l2_existing_tests: test_layer(2, conn, state),
            l2_5_business: not_checked_layer(3),
            l3_typecheck: not_checked_layer(4),
            l4_generated_tests: None,
            l5_full_suite: l5,
        },
        verification_integrity: VerificationIntegrityResult {
            tig_verdict: agent_core::types::TigOverallVerdict::NotChecked,
            tig_findings: Vec::new(),
            bard_summary: BardSummary {
                total_tests_run: 0,
                new_failures: 0,
                pre_existing: 0,
                newly_flaky: 0,
                known_flaky: 0,
                passed: 0,
                regressions_fixed: 0,
            },
            eosb_events: Vec::new(),
            mutation_score: None,
        },
        edit_integrity: EditIntegrityResult {
            total_edits: total_edits(conn, state),
            successful_edits: count_successful_edits(conn, &state.session_id),
            fuzzy_matched_edits: count_fuzzy_edits(conn, &state.session_id),
            placeholder_found: false,
            style_violations: 0,
            derived_file_blocks: 0,
        },
        domain_verification: None,
        user_overrides: Vec::new(),
        entities_modified,
        files_modified,
        summary,
        verdict,
        blocking_reasons: failing_criteria(dde)
            .into_iter()
            .map(|(name, _)| name)
            .collect(),
    }
}

/// Write the evidence JSON and mark the session COMPLETED, exactly
/// once (idempotency guard on the current status). Returns true
/// when this call performed the writes.
pub fn write_completion_evidence(
    conn: &Connection,
    state: &PhaseStateMachine,
    evidence: &CompletionEvidence,
) -> bool {
    let status: Option<String> = conn
        .query_row(
            "SELECT status FROM sessions WHERE session_id = ?1",
            rusqlite::params![state.session_id.to_string()],
            |row| row.get(0),
        )
        .ok();
    if status.as_deref() == Some("COMPLETED") {
        return false;
    }
    let json = serde_json::to_string(evidence).unwrap_or_default();
    let _ = conn.execute(
        "UPDATE task_plans SET completion_evidence = ?1 \
         WHERE rowid = (SELECT MAX(rowid) FROM task_plans WHERE session_id = ?2)",
        rusqlite::params![json, state.session_id.to_string()],
    );
    let now = Utc::now().timestamp();
    let affected = conn
        .execute(
            "UPDATE sessions SET status = 'COMPLETED', completed_at = ?1, \
             total_turns = ?2, tokens_used = ?3, updated_at = ?1 \
             WHERE session_id = ?4 AND status <> 'COMPLETED'",
            rusqlite::params![
                now,
                evidence.total_turns,
                evidence.total_tokens_used,
                state.session_id.to_string()
            ],
        )
        .unwrap_or(0);
    affected > 0
}
