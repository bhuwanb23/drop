//! TaskPlan extraction from free-text ORIENT responses (3.1).
//!
//! ORIENT is intentionally not schema-enforced (unlike PLAN): the
//! model is asked for a JSON TaskPlan, and extraction tries, in
//! order: (1) a fenced ```json block, (2) a bare JSON object, (3) a
//! heuristic scan for qualified entity names (`a::b::c`) and source
//! paths. All three failing returns `None` — the caller reprompts
//! while turns remain, then falls back to a task-words plan.

use agent_core::types::{RiskFlag, RiskFlagType, SessionId, TaskComplexity, TaskPlan};
use chrono::Utc;

/// Try all three extraction attempts on `text`.
pub fn extract_task_plan(text: &str, session_id: SessionId, raw_task: &str) -> Option<TaskPlan> {
    if let Some(plan) = from_fenced_json(text, session_id, raw_task) {
        return Some(plan);
    }
    if let Some(plan) = from_bare_json(text, session_id, raw_task) {
        return Some(plan);
    }
    heuristic_plan(text, session_id, raw_task)
}

/// Minimal TaskPlan built from the raw task words — used when
/// ORIENT exhausts its turns without an extractable plan.
pub fn fallback_task_plan(session_id: SessionId, raw_task: &str) -> TaskPlan {
    build_plan(
        session_id,
        raw_task,
        vec![raw_task.to_string()],
        Vec::new(),
        Vec::new(),
        Vec::new(),
        TaskComplexity::Moderate,
        vec![
            "ORIENT produced no extractable TaskPlan; task text used as the only hint".to_string(),
        ],
    )
}

#[allow(clippy::too_many_arguments)]
fn build_plan(
    session_id: SessionId,
    raw_task: &str,
    target_entities: Vec<String>,
    dependency_entities: Vec<String>,
    test_entities: Vec<String>,
    risk_flags: Vec<RiskFlag>,
    estimated_complexity: TaskComplexity,
    ambiguities: Vec<String>,
) -> TaskPlan {
    let has_database_changes = risk_flags
        .iter()
        .any(|flag| flag.flag_type == RiskFlagType::DatabaseMutation);
    let has_concurrent_code = risk_flags
        .iter()
        .any(|flag| flag.flag_type == RiskFlagType::ConcurrencyTouched);
    TaskPlan {
        plan_id: uuid::Uuid::new_v4(),
        session_id,
        created_at: Utc::now(),
        raw_task: raw_task.to_string(),
        target_entities,
        dependency_entities,
        test_entities,
        risk_flags,
        estimated_complexity,
        has_database_changes,
        has_concurrent_code,
        has_ui_changes: false,
        ambiguities,
    }
}

fn from_fenced_json(text: &str, session_id: SessionId, raw_task: &str) -> Option<TaskPlan> {
    let mut rest = text;
    while let Some(start) = rest.find("```") {
        let after_open = &rest[start + 3..];
        let body_start = after_open.find('\n').map_or(after_open.len(), |i| i + 1);
        let block = &after_open[body_start..];
        let end = block.find("```")?;
        if let Ok(value) = serde_json::from_str::<serde_json::Value>(block[..end].trim()) {
            if let Some(plan) = task_plan_from_value(&value, session_id, raw_task) {
                return Some(plan);
            }
        }
        rest = &block[end + 3..];
    }
    None
}

fn from_bare_json(text: &str, session_id: SessionId, raw_task: &str) -> Option<TaskPlan> {
    let start = text.find('{')?;
    let end = text.rfind('}')?;
    if end <= start {
        return None;
    }
    let value: serde_json::Value = serde_json::from_str(&text[start..=end]).ok()?;
    task_plan_from_value(&value, session_id, raw_task)
}

fn string_array(value: &serde_json::Value, keys: &[&str]) -> Vec<String> {
    for key in keys {
        if let Some(items) = value.get(*key).and_then(serde_json::Value::as_array) {
            return items
                .iter()
                .filter_map(serde_json::Value::as_str)
                .map(ToString::to_string)
                .collect();
        }
    }
    Vec::new()
}

fn risk_flag_from_str(text: &str) -> RiskFlag {
    let lower = text.to_ascii_lowercase();
    let flag_type = if lower.contains("database") {
        RiskFlagType::DatabaseMutation
    } else if lower.contains("concurr") {
        RiskFlagType::ConcurrencyTouched
    } else if lower.contains("break") {
        RiskFlagType::BreakingChange
    } else if lower.contains("no test") || lower.contains("untested") {
        RiskFlagType::NoTestCoverage
    } else if lower.contains("derived") {
        RiskFlagType::DerivedFile
    } else {
        RiskFlagType::CrossCommunity
    };
    RiskFlag {
        flag_type,
        description: text.to_string(),
        affected_entities: Vec::new(),
    }
}

fn task_plan_from_value(
    value: &serde_json::Value,
    session_id: SessionId,
    raw_task: &str,
) -> Option<TaskPlan> {
    let targets = string_array(value, &["target_entities", "targets", "entities"]);
    if targets.is_empty() {
        return None;
    }
    let dependencies = string_array(
        value,
        &["dependency_entities", "dependencies", "dependencyEntities"],
    );
    let tests = string_array(value, &["test_entities", "test_coverage", "tests"]);
    let mut risk_flags = Vec::new();
    if let Some(items) = value
        .get("risk_flags")
        .and_then(serde_json::Value::as_array)
    {
        for item in items {
            match item {
                serde_json::Value::String(text) => risk_flags.push(risk_flag_from_str(text)),
                serde_json::Value::Object(_) => {
                    if let Ok(flag) = serde_json::from_value::<RiskFlag>(item.clone()) {
                        risk_flags.push(flag);
                    }
                }
                _ => {}
            }
        }
    }
    let complexity = value
        .get("estimated_complexity")
        .and_then(serde_json::Value::as_str)
        .map_or(TaskComplexity::Moderate, |text| {
            match text.to_ascii_lowercase().as_str() {
                "simple" => TaskComplexity::Simple,
                "complex" => TaskComplexity::Complex,
                _ => TaskComplexity::Moderate,
            }
        });
    let ambiguities = string_array(value, &["ambiguities"]);
    Some(build_plan(
        session_id,
        raw_task,
        targets,
        dependencies,
        tests,
        risk_flags,
        complexity,
        ambiguities,
    ))
}

fn is_identifier(segment: &str) -> bool {
    !segment.is_empty()
        && segment
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && segment
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn heuristic_plan(text: &str, session_id: SessionId, raw_task: &str) -> Option<TaskPlan> {
    let mut targets: Vec<String> = Vec::new();
    let mut tests: Vec<String> = Vec::new();
    for raw_token in text.split_whitespace() {
        let token = raw_token.trim_matches(|c: char| {
            matches!(
                c,
                '"' | '\'' | '`' | '(' | ')' | '[' | ']' | '{' | '}' | '<' | '>' | ',' | ';' | ':'
            ) && !matches!(c, ':')
        });
        let token = token.trim_end_matches(['.', ',', ';']);
        if token.is_empty() {
            continue;
        }
        if token.contains("::") {
            let segments: Vec<&str> = token.split("::").collect();
            if segments.len() >= 2 && segments.iter().all(|s| is_identifier(s.trim_matches(':'))) {
                let qualified = token.trim_matches(':');
                if qualified.contains("test") {
                    if !tests.iter().any(|t| t == qualified) {
                        tests.push(qualified.to_string());
                    }
                } else if !targets.iter().any(|t| t == qualified) {
                    targets.push(qualified.to_string());
                }
                continue;
            }
        }
        if token.contains('/') && (token.ends_with(".rs") || token.contains(".rs:")) {
            let path = token.trim_end_matches(':');
            if !targets.iter().any(|t| t == path) {
                targets.push(path.to_string());
            }
        }
    }
    if targets.is_empty() {
        return None;
    }
    let mut risk_flags = Vec::new();
    if tests.is_empty() {
        risk_flags.push(RiskFlag {
            flag_type: RiskFlagType::NoTestCoverage,
            description: "heuristic extraction found no test entities".to_string(),
            affected_entities: targets.clone(),
        });
    }
    Some(build_plan(
        session_id,
        raw_task,
        targets,
        Vec::new(),
        tests,
        risk_flags,
        TaskComplexity::Moderate,
        vec!["TaskPlan produced by heuristic extraction".to_string()],
    ))
}
