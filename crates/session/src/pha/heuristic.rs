//! Strategy 3 heuristic TaskPlan extraction (sub-phase 3.4;
//! split from extract.rs for the ≤400-line file rule): qualified
//! names, backtick spans, and source paths from free-form model
//! text, filtered against the knowledge graph when one exists.

use agent_core::types::{
    ExtractionStrategy, RiskFlag, RiskFlagType, SessionId, TaskComplexity, TaskPlan,
};
use rusqlite::Connection;

use super::extract::build_plan;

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

fn graph_populated(conn: &Connection) -> bool {
    conn.query_row("SELECT COUNT(*) FROM code_entities", [], |r| {
        r.get::<_, i64>(0)
    })
    .unwrap_or(0)
        > 0
}

/// Exact qualified-name/name lookup in the knowledge graph.
/// Returns (qualified_name, is_test) when the entity exists.
fn resolve_entity(conn: &Connection, candidate: &str) -> Option<(String, bool)> {
    conn.query_row(
        "SELECT qualified_name, is_test FROM code_entities \
         WHERE qualified_name = ?1 OR name = ?1 ORDER BY qualified_name LIMIT 1",
        rusqlite::params![candidate],
        |row| Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)? != 0)),
    )
    .ok()
}

fn keyword_complexity(text: &str) -> TaskComplexity {
    let lower = text.to_ascii_lowercase();
    const COMPLEX: [&str; 4] = [
        "complex",
        "many dependencies",
        "cross-module",
        "architectural",
    ];
    const MODERATE: [&str; 4] = [
        "moderate",
        "several functions",
        "multiple files",
        "some callers",
    ];
    const SIMPLE: [&str; 4] = ["simple", "straightforward", "single function", "one file"];
    if COMPLEX.iter().any(|w| lower.contains(w)) {
        TaskComplexity::Complex
    } else if MODERATE.iter().any(|w| lower.contains(w)) {
        TaskComplexity::Moderate
    } else if SIMPLE.iter().any(|w| lower.contains(w)) {
        TaskComplexity::Simple
    } else {
        TaskComplexity::Moderate
    }
}

pub(super) fn heuristic_plan(
    text: &str,
    session_id: SessionId,
    raw_task: &str,
    conn: &Connection,
) -> TaskPlan {
    let populated = graph_populated(conn);
    let mut targets: Vec<String> = Vec::new();
    let mut tests: Vec<String> = Vec::new();

    // Candidate bucketing: resolve against the graph when one
    // exists (hallucinated names are dropped); keep the raw name
    // for unindexed projects where nothing can be verified.
    let consider = |name: &str, targets: &mut Vec<String>, tests: &mut Vec<String>| {
        if let Some((qualified, is_test)) = resolve_entity(conn, name) {
            let bucket = if is_test || qualified.contains("test") {
                tests
            } else {
                targets
            };
            if !bucket.contains(&qualified) {
                bucket.push(qualified);
            }
        } else if !populated {
            let bucket = if name.contains("test") {
                tests
            } else {
                targets
            };
            let owned = name.to_string();
            if !bucket.contains(&owned) {
                bucket.push(owned);
            }
        }
    };

    // Backtick-quoted spans first (`auth::token::validate`, `validate`).
    for (index, span) in text.split('`').enumerate() {
        if index % 2 == 1 {
            let span = span.trim();
            if span.contains("::") || is_identifier(span) {
                consider(span, &mut targets, &mut tests);
            }
        }
    }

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
                consider(token.trim_matches(':'), &mut targets, &mut tests);
                continue;
            }
        }
        if token.contains('/') && (token.ends_with(".rs") || token.contains(".rs:")) {
            let path = token.trim_end_matches(':');
            let in_file: Vec<String> = conn
                .prepare(
                    "SELECT qualified_name FROM code_entities \
                     WHERE file_path LIKE ?1 ORDER BY qualified_name LIMIT 3",
                )
                .and_then(|mut stmt| {
                    let rows = stmt.query_map(rusqlite::params![format!("%{path}")], |row| {
                        row.get::<_, String>(0)
                    })?;
                    rows.collect::<Result<Vec<String>, _>>()
                })
                .unwrap_or_default();
            if in_file.is_empty() {
                if !populated && !targets.iter().any(|t| t == path) {
                    targets.push(path.to_string());
                }
            } else {
                for qualified in in_file {
                    if !targets.contains(&qualified) {
                        targets.push(qualified);
                    }
                }
            }
        }
    }

    let complexity = keyword_complexity(text);
    if targets.is_empty() && tests.is_empty() {
        return build_plan(
            session_id,
            raw_task,
            Vec::new(),
            Vec::new(),
            Vec::new(),
            vec![RiskFlag {
                flag_type: RiskFlagType::CrossCommunity,
                description: "Strategy 3 extraction used — plan may be incomplete".to_string(),
                affected_entities: Vec::new(),
            }],
            complexity,
            vec![
                "ORIENT produced free-form text instead of JSON — plan is approximate".to_string(),
            ],
            ExtractionStrategy::Heuristic,
        );
    }
    let mut risk_flags = Vec::new();
    if tests.is_empty() {
        risk_flags.push(RiskFlag {
            flag_type: RiskFlagType::NoTestCoverage,
            description: "heuristic extraction found no test entities".to_string(),
            affected_entities: targets.clone(),
        });
    }
    build_plan(
        session_id,
        raw_task,
        targets,
        Vec::new(),
        tests,
        risk_flags,
        complexity,
        vec!["TaskPlan produced by heuristic extraction".to_string()],
        ExtractionStrategy::Heuristic,
    )
}
