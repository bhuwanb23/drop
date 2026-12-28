//! TaskPlan extraction from free-text ORIENT responses (3.1, upgraded 3.4).
//!
//! ORIENT is intentionally not schema-enforced (unlike PLAN): the
//! model is asked for a JSON TaskPlan, and extraction tries, in
//! order: (1) a fenced ```json block, with a bounded repair pass
//! for truncated/malformed JSON, (2) an inline JSON object found by
//! scanning from each `{`, (3) a DB-filtered heuristic scan. The
//! heuristic always produces a minimum viable plan, so extraction
//! as a whole is infallible; quality gating lives in `orient.rs`.

use agent_core::types::{
    ExtractionStrategy, RiskFlag, RiskFlagType, SessionId, TaskComplexity, TaskPlan,
};
use chrono::Utc;
use rusqlite::Connection;

/// One successful extraction: the plan plus the strategy that won.
pub struct ExtractionOutcome {
    pub plan: TaskPlan,
    pub strategy: ExtractionStrategy,
}

/// Try all three extraction strategies on `text`, in priority order.
pub fn extract_task_plan(
    text: &str,
    session_id: SessionId,
    raw_task: &str,
    conn: &Connection,
) -> ExtractionOutcome {
    if let Some(plan) = from_fenced_json(text, session_id, raw_task) {
        return ExtractionOutcome {
            plan,
            strategy: ExtractionStrategy::JsonBlock,
        };
    }
    if let Some(plan) = from_inline_json(text, session_id, raw_task) {
        return ExtractionOutcome {
            plan,
            strategy: ExtractionStrategy::InlineJson,
        };
    }
    ExtractionOutcome {
        plan: super::heuristic::heuristic_plan(text, session_id, raw_task, conn),
        strategy: ExtractionStrategy::Heuristic,
    }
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
        ExtractionStrategy::Heuristic,
    )
}

#[allow(clippy::too_many_arguments)]
pub(super) fn build_plan(
    session_id: SessionId,
    raw_task: &str,
    target_entities: Vec<String>,
    dependency_entities: Vec<String>,
    test_entities: Vec<String>,
    risk_flags: Vec<RiskFlag>,
    estimated_complexity: TaskComplexity,
    ambiguities: Vec<String>,
    extraction_strategy: ExtractionStrategy,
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
        extraction_strategy,
    }
}

/// Bounded repair for the truncation patterns models produce at
/// response-length limits: trailing commas before `}`/`]`,
/// missing final closers, and an unterminated final string.
fn repair_json(input: &str) -> String {
    let chars: Vec<char> = input.chars().collect();
    let mut out = String::with_capacity(input.len());
    let mut stack: Vec<char> = Vec::new();
    let mut in_string = false;
    let mut escaped = false;
    for (idx, ch) in chars.iter().enumerate() {
        let c = *ch;
        if in_string {
            out.push(c);
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                in_string = false;
            }
            continue;
        }
        match c {
            '"' => {
                in_string = true;
                out.push(c);
            }
            '{' | '[' => {
                stack.push(c);
                out.push(c);
            }
            '}' | ']' => {
                stack.pop();
                out.push(c);
            }
            ',' => {
                let next = chars[idx + 1..].iter().find(|n| !n.is_whitespace());
                if !matches!(next, Some('}') | Some(']')) {
                    out.push(c);
                }
            }
            _ => out.push(c),
        }
    }
    if in_string {
        out.push('"');
    }
    // A comma dangling at EOF would sit before the closers below.
    let trimmed_len = out.trim_end().len();
    if out[..trimmed_len].ends_with(',') {
        out.truncate(trimmed_len - 1);
    }
    while let Some(open) = stack.pop() {
        out.push(if open == '{' { '}' } else { ']' });
    }
    out
}

fn parse_with_repair(block: &str) -> Option<serde_json::Value> {
    let trimmed = block.trim();
    if let Ok(value) = serde_json::from_str::<serde_json::Value>(trimmed) {
        return Some(value);
    }
    let repaired = repair_json(trimmed);
    serde_json::from_str::<serde_json::Value>(&repaired).ok()
}

fn from_fenced_json(text: &str, session_id: SessionId, raw_task: &str) -> Option<TaskPlan> {
    let mut rest = text;
    while let Some(start) = rest.find("```") {
        let after_open = &rest[start + 3..];
        let body_start = after_open.find('\n').map_or(after_open.len(), |i| i + 1);
        let block = &after_open[body_start..];
        let end = block.find("```")?;
        if let Some(value) = parse_with_repair(&block[..end]) {
            if let Some(plan) =
                task_plan_from_value(&value, session_id, raw_task, ExtractionStrategy::JsonBlock)
            {
                return Some(plan);
            }
        }
        rest = &block[end + 3..];
    }
    None
}

/// Strategy 2: try parsing from each `{` in the text; accept the
/// first object carrying both TaskPlan gate keys.
fn from_inline_json(text: &str, session_id: SessionId, raw_task: &str) -> Option<TaskPlan> {
    for (start, _) in text.match_indices('{') {
        let mut stream =
            serde_json::Deserializer::from_str(&text[start..]).into_iter::<serde_json::Value>();
        if let Some(Ok(value)) = stream.next() {
            if value.get("target_entities").is_some() && value.get("estimated_complexity").is_some()
            {
                if let Some(plan) = task_plan_from_value(
                    &value,
                    session_id,
                    raw_task,
                    ExtractionStrategy::InlineJson,
                ) {
                    return Some(plan);
                }
            }
        }
    }
    None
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
    strategy: ExtractionStrategy,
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
        strategy,
    ))
}

// ─── Quality scoring + validation ─────────────────────────────────

fn graph_entity_count(conn: &Connection) -> i64 {
    conn.query_row("SELECT COUNT(*) FROM code_entities", [], |r| {
        r.get::<_, i64>(0)
    })
    .unwrap_or(0)
}

fn entity_exists(conn: &Connection, name: &str) -> bool {
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM code_entities WHERE qualified_name = ?1 OR name = ?1)",
        rusqlite::params![name],
        |r| r.get::<_, bool>(0),
    )
    .unwrap_or(false)
}

/// Averaged quality score (guide): entity confidence (neutral 1.0
/// when the graph is empty — unindexed projects cannot disprove
/// names), coverage confidence, strategy confidence, completeness.
pub fn quality_score(conn: &Connection, plan: &TaskPlan, strategy: ExtractionStrategy) -> f32 {
    let populated = graph_entity_count(conn) > 0;
    let entity_confidence = if !populated {
        1.0
    } else if plan.target_entities.is_empty() {
        0.0
    } else {
        let found = plan
            .target_entities
            .iter()
            .filter(|name| entity_exists(conn, name))
            .count();
        found as f32 / plan.target_entities.len() as f32
    };
    let coverage_confidence = if plan.target_entities.is_empty() {
        0.0
    } else {
        let covered = plan
            .target_entities
            .iter()
            .filter(|target| {
                let last = target.rsplit("::").next().unwrap_or_default();
                !last.is_empty() && plan.test_entities.iter().any(|test| test.contains(last))
            })
            .count();
        covered as f32 / plan.target_entities.len() as f32
    };
    let strategy_confidence = match strategy {
        ExtractionStrategy::JsonBlock => 1.0,
        ExtractionStrategy::InlineJson => 0.85,
        ExtractionStrategy::Heuristic => 0.4,
    };
    let completeness_score = if plan.target_entities.is_empty() {
        0.5
    } else {
        1.0
    };
    (entity_confidence + coverage_confidence + strategy_confidence + completeness_score) / 4.0
}

/// Flag hallucinated target entities (populated graph only).
/// Extraction never fails on validation — this only annotates.
pub fn validate_plan(conn: &Connection, plan: &mut TaskPlan) {
    if graph_entity_count(conn) == 0 {
        return;
    }
    for target in plan.target_entities.clone() {
        if !entity_exists(conn, &target)
            && !plan
                .risk_flags
                .iter()
                .any(|f| f.description.contains(&target))
        {
            plan.risk_flags.push(RiskFlag {
                flag_type: RiskFlagType::EntityNotFound,
                description: format!("entity not found in knowledge graph: {target}"),
                affected_entities: vec![target],
            });
        }
    }
}
