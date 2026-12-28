//! Helpers for log formatting that live outside `format.rs` to keep files
//! small: tool summaries and longer event messages.

use crate::types::Severity;

use super::event::TraceEvent;
use super::format::FormattedLog;
use super::log::LogTag;

pub(super) fn budget_log(event: &TraceEvent) -> FormattedLog {
    let TraceEvent::BudgetStateChanged {
        previous_state,
        new_state,
        tokens_at_transition,
        budget_total,
        fraction_consumed,
    } = event
    else {
        unreachable!()
    };
    FormattedLog {
        tag: LogTag::Budget,
        message: format!(
            "Budget: {previous_state} → {new_state} ({tokens_at_transition} / {budget_total} tokens, {:.1}%)",
            fraction_consumed * 100.0
        ),
        full_content: None,
        severity: match new_state {
            crate::types::BudgetState::Nominal => Severity::Info,
            crate::types::BudgetState::Warning => Severity::Warning,
            crate::types::BudgetState::Critical | crate::types::BudgetState::Exhausted => {
                Severity::Blocker
            }
        },
        verbose_only: false,
    }
}

pub(super) fn compaction_log(event: &TraceEvent) -> FormattedLog {
    let TraceEvent::CompactionRan {
        tokens_before,
        tokens_after,
        tokens_saved,
        trigger_reason,
        ..
    } = event
    else {
        unreachable!()
    };
    let percent = if *tokens_before == 0 {
        0.0
    } else {
        *tokens_saved as f64 / *tokens_before as f64 * 100.0
    };
    FormattedLog {
        tag: LogTag::Info,
        message: format!(
            "Context compaction ({trigger_reason}): {tokens_before} → {tokens_after} tokens ({percent:.1}% reduction)"
        ),
        full_content: None,
        severity: Severity::Info,
        verbose_only: false,
    }
}

pub(super) fn checkpoint_log(event: &TraceEvent) -> FormattedLog {
    let TraceEvent::CheckpointSaved {
        checkpoint_number,
        nodes_complete,
        tests_passing,
        ..
    } = event
    else {
        unreachable!()
    };
    FormattedLog {
        tag: LogTag::Info,
        message: format!(
            "Checkpoint #{checkpoint_number} saved — {nodes_complete} nodes complete, {tests_passing} tests passing"
        ),
        full_content: None,
        severity: Severity::Info,
        verbose_only: false,
    }
}

pub(super) fn impossibility_log(event: &TraceEvent) -> FormattedLog {
    let TraceEvent::ImpossibilityDeclared {
        declaration,
        turns_spent_before_declaration,
    } = event
    else {
        unreachable!()
    };
    FormattedLog {
        tag: LogTag::Error,
        message: format!(
            "INFEASIBLE: {} — {}",
            declaration.category, declaration.specific_constraint
        ),
        full_content: Some(format!(
            "confidence: {:?}, turns spent: {turns_spent_before_declaration}, feasible if: {}",
            declaration.confidence, declaration.what_would_make_feasible
        )),
        severity: Severity::Blocker,
        verbose_only: false,
    }
}

pub(super) fn session_started_log(event: &TraceEvent) -> FormattedLog {
    let TraceEvent::SessionStarted {
        task_description,
        git_branch,
        token_budget,
        ..
    } = event
    else {
        unreachable!()
    };
    FormattedLog {
        tag: LogTag::Info,
        message: format!("── Session started — {task_description} ──"),
        full_content: Some(format!(
            "branch: {git_branch}, budget: {token_budget} tokens"
        )),
        severity: Severity::Info,
        verbose_only: false,
    }
}

pub(super) fn session_ended_log(event: &TraceEvent) -> FormattedLog {
    let TraceEvent::SessionEnded {
        final_status,
        verdict,
        total_tokens,
        total_turns,
        ..
    } = event
    else {
        unreachable!()
    };
    FormattedLog {
        tag: LogTag::Info,
        message: format!(
            "── Session ended — {final_status}, {verdict}, {total_turns} turns, {total_tokens} tokens ──"
        ),
        full_content: None,
        severity: Severity::Info,
        verbose_only: false,
    }
}

pub(super) fn user_override_log(event: &TraceEvent) -> FormattedLog {
    let TraceEvent::UserOverrideRecorded { check_skipped, .. } = event else {
        unreachable!()
    };
    FormattedLog {
        tag: LogTag::Warn,
        message: format!(
            "User override accepted — {check_skipped} excluded from verification. Recorded in CompletionEvidence."
        ),
        full_content: None,
        severity: Severity::Warning,
        verbose_only: false,
    }
}

pub(super) fn esce_log(event: &TraceEvent) -> FormattedLog {
    let TraceEvent::EsceClassified {
        esce_layer,
        root_signal,
        edit_authorized,
        ..
    } = event
    else {
        unreachable!()
    };
    FormattedLog {
        tag: if *edit_authorized {
            LogTag::Info
        } else {
            LogTag::Warn
        },
        message: format!(
            "ESCE: Layer {esce_layer} ({}) — {root_signal}. {}",
            layer_name(*esce_layer),
            if *edit_authorized {
                "Code edit authorized."
            } else {
                "No code edit authorized."
            }
        ),
        full_content: None,
        severity: if *edit_authorized {
            Severity::Info
        } else {
            Severity::Warning
        },
        verbose_only: false,
    }
}

pub(super) fn tier_assignment_log(event: &TraceEvent) -> FormattedLog {
    let TraceEvent::TierAssignment {
        tier1_model,
        tier2_model,
        tier3_model,
        quality,
        usable,
        ..
    } = event
    else {
        unreachable!()
    };
    let degraded = !*usable || quality != "Optimal";
    FormattedLog {
        tag: if degraded {
            LogTag::Warn
        } else {
            LogTag::Info
        },
        message: format!(
            "tier assignment: T1={tier1_model} T2={tier2_model} T3={tier3_model} (quality {quality})"
        ),
        full_content: None,
        severity: if degraded {
            Severity::Warning
        } else {
            Severity::Info
        },
        verbose_only: false,
    }
}

pub(super) fn ollama_health_log(event: &TraceEvent) -> FormattedLog {
    let TraceEvent::OllamaHealthCheck {
        reachable,
        model_count,
        generative_model_count,
        embedding_model_count,
        capability,
        failure_reason,
        check_duration_ms,
        ..
    } = event
    else {
        unreachable!()
    };
    let degraded = !*reachable || failure_reason.is_some();
    FormattedLog {
        tag: if degraded {
            LogTag::Warn
        } else {
            LogTag::Info
        },
        message: format!(
            "ollama health check: {capability} — {model_count} models ({generative_model_count} generative, {embedding_model_count} embedding) in {check_duration_ms}ms"
        ),
        full_content: None,
        severity: if degraded {
            Severity::Warning
        } else {
            Severity::Info
        },
        verbose_only: false,
    }
}

pub(super) fn git_log(event: &TraceEvent) -> FormattedLog {
    let TraceEvent::GitOperationPerformed {
        operation,
        commit_hash,
        files_affected,
        gdes_findings,
        ..
    } = event
    else {
        unreachable!()
    };
    let hash = commit_hash
        .as_ref()
        .map(|h| format!(" {}", truncate_chars(h, 8)))
        .unwrap_or_default();
    let warned = gdes_findings
        .iter()
        .any(|f| format!("{}", f.verdict) != "PASS");
    FormattedLog {
        tag: if warned { LogTag::Warn } else { LogTag::Info },
        message: format!(
            "git {} {} — {} file{}",
            format!("{operation}").to_lowercase(),
            hash.trim(),
            files_affected.len(),
            if files_affected.len() == 1 { "" } else { "s" }
        ),
        full_content: (!gdes_findings.is_empty())
            .then(|| format!("{} GDES finding(s)", gdes_findings.len())),
        severity: if warned {
            Severity::Warning
        } else {
            Severity::Info
        },
        verbose_only: false,
    }
}

pub(super) fn scsg_log(event: &TraceEvent) -> FormattedLog {
    let TraceEvent::ScsgAuditCompleted {
        package_name,
        package_version,
        overall_verdict,
        blocking_reason,
        ..
    } = event
    else {
        unreachable!()
    };
    let verdict = overall_verdict.to_uppercase();
    let mut message = format!("[SCSG] {package_name}@{package_version}: {verdict}");
    if let Some(reason) = blocking_reason {
        message.push_str(&format!(" — {reason}"));
    }
    FormattedLog {
        tag: match verdict.as_str() {
            "PASS" => LogTag::Info,
            "WARN" => LogTag::Warn,
            _ => LogTag::Error,
        },
        message,
        full_content: None,
        severity: match verdict.as_str() {
            "PASS" => Severity::Info,
            "WARN" => Severity::Warning,
            _ => Severity::Blocker,
        },
        verbose_only: false,
    }
}

fn layer_name(layer: crate::types::EsceLayer) -> &'static str {
    match layer {
        crate::types::EsceLayer::Code => "Code",
        crate::types::EsceLayer::Environment => "Environment",
        crate::types::EsceLayer::Dependency => "Dependency",
        crate::types::EsceLayer::Network => "Network",
    }
}

/// Brief key-parameter summary for tool call log lines.
pub(super) fn params_summary(tool_name: &str, params: &serde_json::Value) -> String {
    let Some(obj) = params.as_object() else {
        return truncate_chars(&params.to_string(), 80);
    };
    let keys: &[&str] = match tool_name {
        "edit_file" => &["file_path", "path"],
        "run_tests" => &["filter", "test", "target", "targets"],
        "search_code" => &["query", "pattern"],
        "get_entity" => &["entity", "qualified_name", "name"],
        "get_file" => &["file_path", "path"],
        "run_command" => &["command"],
        _ => &[
            "file_path",
            "path",
            "query",
            "pattern",
            "entity",
            "name",
            "command",
            "target",
        ],
    };
    for key in keys {
        if let Some(value) = obj.get(*key) {
            return value_summary(value);
        }
    }
    if let Some((key, value)) = obj.iter().next() {
        return format!("{key}={}", value_summary(value));
    }
    String::new()
}

fn value_summary(value: &serde_json::Value) -> String {
    let text = match value {
        serde_json::Value::String(s) => s.clone(),
        serde_json::Value::Array(items) => items
            .iter()
            .map(value_summary)
            .collect::<Vec<_>>()
            .join(", "),
        other => other.to_string(),
    };
    truncate_chars(&text, 80)
}

pub(super) fn result_summary(tool_name: &str, output: &serde_json::Value) -> String {
    let obj = output.as_object();
    if tool_name == "run_tests" {
        if let Some(obj) = obj {
            let passed = obj.get("passed").and_then(|v| v.as_u64());
            let total = obj
                .get("total")
                .or_else(|| obj.get("tests"))
                .and_then(|v| v.as_u64());
            let failures = obj
                .get("new_failures")
                .and_then(|v| v.as_u64())
                .unwrap_or(0);
            if let (Some(p), Some(t)) = (passed, total) {
                return format!("run_tests: {p}/{t} PASS, {failures} NEW_FAILURE");
            }
        }
    }
    if tool_name == "edit_file" {
        let lines = obj
            .and_then(|o| o.get("lines_changed"))
            .and_then(|v| v.as_u64());
        return match lines {
            Some(n) => format!("edit_file success — {n} lines changed"),
            None => "edit_file success".to_string(),
        };
    }
    if tool_name == "search_code" {
        let count = match output {
            serde_json::Value::Array(items) => Some(items.len()),
            other => obj
                .and_then(|o| o.get("results"))
                .and_then(|v| v.as_array())
                .map(|a| a.len())
                .or_else(|| {
                    other
                        .get("count")
                        .and_then(|v| v.as_u64())
                        .map(|n| n as usize)
                }),
        };
        if let Some(count) = count {
            return format!("search_code: {count} results returned");
        }
        return "search_code: results returned".to_string();
    }
    if let Some(obj) = obj {
        if let Some(summary) = obj.get("summary").and_then(|v| v.as_str()) {
            return format!("{tool_name}: {}", truncate_chars(summary, 100));
        }
    }
    if let serde_json::Value::String(text) = output {
        return format!("{tool_name}: {}", truncate_chars(text, 100));
    }
    format!("{tool_name}: {}", truncate_chars(&output.to_string(), 100))
}

pub(super) fn truncate_chars(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    if max <= 1 {
        return "…".to_string();
    }
    let mut out: String = text.chars().take(max - 1).collect();
    out.push('…');
    out
}
