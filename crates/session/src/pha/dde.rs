//! Definition-of-Done Engine evaluation (sub-phase 3.7): the five
//! Phase 3 MVP criteria as typed `CriteriaResult`s, computed from
//! the action trace (no model calls); shared by the task_complete
//! tool, the dispatcher gate, VERIFY traces, and evidence assembly.
//! Criteria: ENTITY_EDITED (traced edits + file exists), CALLER_UPDATED
//! (NotRequired until Phase 5), TESTS_PASS (latest run_tests, VERIFY
//! preferred), LINT_PASS (latest VERIFY lint; NotRequired if none),
//! ALL_NODES_COMPLETE (detector count vs plan nodes).

use std::path::Path;

use agent_core::types::{CriteriaResult, DdeCriteria, SessionId};
use rusqlite::Connection;
use serde_json::Value;

/// `run_command` prefixes allowed in VERIFY (the lint exception)
/// and recognized by the LINT_PASS checker.
pub const LINT_COMMAND_PREFIXES: [&str; 7] = [
    "cargo clippy",
    "cargo fmt --check",
    "ruff check",
    "flake8",
    "eslint",
    "npx eslint",
    "go vet",
];

pub fn is_lint_command(command: &str) -> bool {
    let trimmed = command.trim();
    LINT_COMMAND_PREFIXES
        .iter()
        .any(|prefix| trimmed.starts_with(prefix))
}

fn find_key<'a>(value: &'a Value, key: &str) -> Option<&'a Value> {
    match value {
        Value::Object(map) => {
            if let Some(found) = map.get(key) {
                return Some(found);
            }
            map.values().find_map(|v| find_key(v, key))
        }
        Value::Array(items) => items.iter().find_map(|v| find_key(v, key)),
        _ => None,
    }
}

fn parse_json(text: &str) -> Option<Value> {
    serde_json::from_str(text).ok()
}

fn tool_rows(
    conn: &Connection,
    session_id: &SessionId,
    tool_name: &str,
) -> Vec<(String, String, String)> {
    // (tool_output, phase, tool_call_id) newest first.
    let Ok(mut stmt) = conn.prepare(
        "SELECT coalesce(tool_output,''), coalesce(phase,''), coalesce(tool_call_id,'') \
         FROM action_trace WHERE session_id = ?1 AND tool_name = ?2 \
         AND action_type = 'TOOL_RESULT' ORDER BY rowid DESC",
    ) else {
        return Vec::new();
    };
    let Ok(rows) = stmt.query_map(
        rusqlite::params![session_id.to_string(), tool_name],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    ) else {
        return Vec::new();
    };
    rows.filter_map(Result::ok).collect()
}

fn output_success(output: &Value) -> bool {
    matches!(find_key(output, "success"), Some(Value::Bool(true)))
}

/// Paths of files successfully edited/created this session (deduped,
/// first-seen order from the trace's newest edit backwards).
pub fn successful_edit_paths(conn: &Connection, session_id: &SessionId) -> Vec<String> {
    let mut paths: Vec<String> = Vec::new();
    for tool in ["edit_file", "create_file"] {
        for (output_text, _phase, _call_id) in tool_rows(conn, session_id, tool) {
            let Some(output) = parse_json(&output_text) else {
                continue;
            };
            if !output_success(&output) {
                continue;
            }
            let path = find_key(&output, "path")
                .or_else(|| find_key(&output, "file_path"))
                .and_then(Value::as_str)
                .map(str::to_string);
            if let Some(path) = path {
                if !paths.contains(&path) {
                    paths.push(path);
                }
            }
        }
    }
    paths
}

fn entity_edited(conn: &Connection, session_id: &SessionId, project_root: &Path) -> CriteriaResult {
    let paths = successful_edit_paths(conn, session_id);
    if paths.is_empty() {
        return CriteriaResult::Fail {
            reason: "No successful file edits found in this session. \
                     Action required: Edit at least one entity from the ValidatedEditPlan."
                .to_string(),
        };
    }
    let any_exists = paths.iter().any(|p| {
        let candidate = Path::new(p);
        let full = if candidate.is_absolute() {
            candidate.to_path_buf()
        } else {
            project_root.join(candidate)
        };
        full.exists()
    });
    if any_exists {
        CriteriaResult::Pass
    } else {
        CriteriaResult::Fail {
            reason: format!("Edited files no longer exist on disk: {}", paths.join(", ")),
        }
    }
}

pub(crate) struct LatestTests {
    pub(crate) pass: u64,
    pub(crate) fail: u64,
    pub(crate) failing_names: Vec<String>,
    pub(crate) from_verify: bool,
}

fn parse_run_tests_output(value: &Value) -> Option<LatestTests> {
    let pass = find_key(value, "pass_count")?.as_u64()?;
    let fail = find_key(value, "fail_count")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let mut failing_names = Vec::new();
    if let Some(results) = find_key(value, "results").and_then(Value::as_array) {
        for entry in results {
            let passed = match find_key(entry, "passed") {
                Some(Value::Bool(b)) => Some(*b),
                _ => find_key(entry, "status")
                    .and_then(Value::as_str)
                    .map(|s| matches!(s, "passed" | "pass" | "ok" | "ignored" | "skipped")),
            };
            if passed == Some(false) {
                if let Some(name) = ["name", "test", "test_name"]
                    .iter()
                    .find_map(|k| find_key(entry, k).and_then(Value::as_str))
                {
                    failing_names.push(name.to_string());
                }
            }
        }
    }
    Some(LatestTests {
        pass,
        fail,
        failing_names,
        from_verify: false,
    })
}

pub(crate) fn latest_tests(conn: &Connection, session_id: &SessionId) -> Option<LatestTests> {
    let rows = tool_rows(conn, session_id, "run_tests");
    let chosen = rows
        .iter()
        .find(|(_, phase, _)| phase == "VERIFY")
        .or_else(|| rows.first())?;
    let mut latest = parse_run_tests_output(&parse_json(&chosen.0)?)?;
    latest.from_verify = chosen.1 == "VERIFY";
    Some(latest)
}

fn tests_pass(conn: &Connection, session_id: &SessionId) -> CriteriaResult {
    match latest_tests(conn, session_id) {
        Some(r) if r.pass > 0 && r.fail == 0 => CriteriaResult::Pass,
        Some(r) => {
            let names = if r.failing_names.is_empty() {
                String::new()
            } else {
                let shown = r.failing_names.iter().take(5).cloned().collect::<Vec<_>>();
                let mut text = shown.join(", ");
                if r.failing_names.len() > 5 {
                    text.push_str(&format!(" (+{} more)", r.failing_names.len() - 5));
                }
                format!(": {text}")
            };
            CriteriaResult::Fail {
                reason: format!(
                    "{} test(s) failing in latest run_tests{names}. \
                     Action required: Fix the failing tests.",
                    r.fail
                ),
            }
        }
        None => CriteriaResult::Fail {
            reason: "run_tests was never called with passing results in this session. \
                     Action required: Run the test suite."
                .to_string(),
        },
    }
}

fn lint_pass(conn: &Connection, session_id: &SessionId) -> CriteriaResult {
    // Latest VERIFY-phase run_command TOOL_CALL whose command is
    // lint-shaped; pair it with its TOOL_RESULT by call id.
    let calls: Vec<(String, String)> = {
        let Ok(mut stmt) = conn.prepare(
            "SELECT coalesce(tool_input,''), coalesce(tool_call_id,'') \
             FROM action_trace WHERE session_id = ?1 AND tool_name = 'run_command' \
             AND action_type = 'TOOL_CALL' AND phase = 'VERIFY' ORDER BY rowid DESC",
        ) else {
            return CriteriaResult::NotRequired {
                justification: "Lint not run during VERIFY — will be enforced in \
                                Phase 4's SIM Layer 5"
                    .to_string(),
            };
        };
        let Ok(rows) = stmt.query_map(rusqlite::params![session_id.to_string()], |row| {
            Ok((row.get(0)?, row.get(1)?))
        }) else {
            return CriteriaResult::NotRequired {
                justification: "Lint not run during VERIFY — will be enforced in \
                                Phase 4's SIM Layer 5"
                    .to_string(),
            };
        };
        rows.filter_map(Result::ok).collect()
    };
    let latest_lint = calls.iter().find_map(|(input, call_id)| {
        let parsed = parse_json(input)?;
        let command = find_key(&parsed, "command")?.as_str()?;
        if is_lint_command(command) {
            Some((command.to_string(), call_id.clone()))
        } else {
            None
        }
    });
    let Some((command, call_id)) = latest_lint else {
        return CriteriaResult::NotRequired {
            justification: "Lint not run during VERIFY — will be enforced in \
                            Phase 4's SIM Layer 5"
                .to_string(),
        };
    };
    let output_text = conn
        .query_row(
            "SELECT coalesce(tool_output,'') FROM action_trace \
             WHERE session_id = ?1 AND tool_call_id = ?2 AND action_type = 'TOOL_RESULT'",
            rusqlite::params![session_id.to_string(), call_id],
            |row| row.get::<_, String>(0),
        )
        .unwrap_or_default();
    let Some(output) = parse_json(&output_text) else {
        return CriteriaResult::NotRequired {
            justification: "Lint run produced no readable result in VERIFY".to_string(),
        };
    };
    let exit_code = find_key(&output, "exit_code").and_then(Value::as_i64);
    match exit_code {
        Some(0) => CriteriaResult::Pass,
        Some(code) => {
            let tail = ["stdout", "stderr"]
                .iter()
                .find_map(|k| find_key(&output, k).and_then(Value::as_str))
                .and_then(|s| s.lines().find(|l| !l.trim().is_empty()))
                .map_or_else(String::new, |l| {
                    format!(": {}", l.chars().take(160).collect::<String>())
                });
            CriteriaResult::Fail {
                reason: format!("Lint command `{command}` exited {code}{tail}"),
            }
        }
        None => CriteriaResult::NotRequired {
            justification: "Lint run produced no exit code in VERIFY".to_string(),
        },
    }
}

fn all_nodes_complete(conn: &Connection, session_id: &SessionId) -> CriteriaResult {
    let completed: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM action_trace \
             WHERE session_id = ?1 AND action_type = 'NODE_COMPLETION_DETECTED'",
            rusqlite::params![session_id.to_string()],
            |row| row.get(0),
        )
        .unwrap_or(0);
    let nodes_json: Option<String> = conn
        .query_row(
            "SELECT nodes FROM task_plans WHERE session_id = ?1 ORDER BY rowid DESC LIMIT 1",
            rusqlite::params![session_id.to_string()],
            |row| row.get(0),
        )
        .unwrap_or(None);
    let total = nodes_json
        .as_deref()
        .and_then(|s| serde_json::from_str::<Value>(s).ok())
        .and_then(|v| v.as_array().map(Vec::len))
        .unwrap_or(0);
    if total == 0 || completed >= i64::try_from(total).unwrap_or(i64::MAX) {
        CriteriaResult::Pass
    } else {
        CriteriaResult::Fail {
            reason: format!(
                "{completed}/{total} TDG nodes complete. \
                 Action required: Finish the remaining nodes before completing."
            ),
        }
    }
}

/// Evaluate all five Phase 3 MVP criteria for one session.
pub fn evaluate_dde(conn: &Connection, session_id: &SessionId, project_root: &Path) -> DdeCriteria {
    DdeCriteria {
        entity_edited: entity_edited(conn, session_id, project_root),
        caller_updated: CriteriaResult::NotRequired {
            justification: "Signature comparison unavailable in Phase 3 MVP — \
                            deferred to Phase 5"
                .to_string(),
        },
        tests_pass: tests_pass(conn, session_id),
        lint_pass: lint_pass(conn, session_id),
        all_nodes_complete: all_nodes_complete(conn, session_id),
    }
}

/// Short label for traces/reports (`Pass`/`Fail`/`NotRequired`/`Partial`).
pub fn criteria_label(result: &CriteriaResult) -> &'static str {
    match result {
        CriteriaResult::Pass => "Pass",
        CriteriaResult::Fail { .. } => "Fail",
        CriteriaResult::NotRequired { .. } => "NotRequired",
        CriteriaResult::Partial { .. } => "Partial",
    }
}

fn blocking(result: &CriteriaResult) -> Option<String> {
    match result {
        CriteriaResult::Fail { reason } => Some(reason.clone()),
        CriteriaResult::Partial { failing, .. } if !failing.is_empty() => {
            Some(format!("{} failing: {}", failing.len(), failing.join(", ")))
        }
        _ => None,
    }
}

/// (criterion name, detail) for every blocking criterion, guide order.
pub fn failing_criteria(dde: &DdeCriteria) -> Vec<(String, String)> {
    let named: [(&str, &CriteriaResult); 5] = [
        ("ENTITY_EDITED", &dde.entity_edited),
        ("CALLER_UPDATED", &dde.caller_updated),
        ("TESTS_PASS", &dde.tests_pass),
        ("LINT_PASS", &dde.lint_pass),
        ("ALL_NODES_COMPLETE", &dde.all_nodes_complete),
    ];
    named
        .iter()
        .filter_map(|(name, result)| blocking(result).map(|r| (name.to_string(), r)))
        .collect()
}

/// Unmet criteria with detail reasons (gate + pending-evidence use).
pub fn unmet_criteria(
    conn: &Connection,
    session_id: &SessionId,
    project_root: &Path,
) -> Vec<(String, String)> {
    failing_criteria(&evaluate_dde(conn, session_id, project_root))
}

/// Criterion names only (legacy `missing_criteria` shape).
pub fn missing_criteria(
    conn: &Connection,
    session_id: &SessionId,
    project_root: &Path,
) -> Vec<String> {
    unmet_criteria(conn, session_id, project_root)
        .into_iter()
        .map(|(name, _)| name)
        .collect()
}

/// Successful edit/create TOOL_RESULT count (evidence edit_integrity).
pub(crate) fn count_successful_edits(conn: &Connection, session_id: &SessionId) -> u32 {
    let mut count: u32 = 0;
    for tool in ["edit_file", "create_file"] {
        for (output_text, _phase, _call_id) in tool_rows(conn, session_id, tool) {
            if let Some(output) = parse_json(&output_text) {
                if output_success(&output) {
                    count = count.saturating_add(1);
                }
            }
        }
    }
    count
}

/// Successful edits whose RFEE stage was not an exact match.
pub(crate) fn count_fuzzy_edits(conn: &Connection, session_id: &SessionId) -> u32 {
    let mut count: u32 = 0;
    for tool in ["edit_file", "create_file"] {
        for (output_text, _phase, _call_id) in tool_rows(conn, session_id, tool) {
            let Some(output) = parse_json(&output_text) else {
                continue;
            };
            if !output_success(&output) {
                continue;
            }
            let staged = find_key(&output, "applied_stage").and_then(Value::as_str);
            if staged.is_some_and(|s| s != "exact_match") {
                count = count.saturating_add(1);
            }
        }
    }
    count
}
