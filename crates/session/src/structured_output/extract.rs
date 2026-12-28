//! Extraction fallback (sub-phase 2.5): when structured output fails
//! completely (unparseable JSON, correction exhaustion), recover the
//! essential plan data from free-form text by pattern scanning. The
//! result is flagged (`fallback_extraction_used`, confidence < 1.0) so
//! EXECUTE can warn before trusting it.

use agent_core::types::{ChangeType, TaskComplexity, ValidatedEditPlan, ValidatedTDGNode};

use super::validate::expected_budget;

/// Try to recover a plan from arbitrary model text. Returns `None`
/// when no entity candidates are found at all.
pub fn extract_plan(text: &str) -> Option<ValidatedEditPlan> {
    let mut entities = qualified_name_values(text);
    let json_pattern_found = !entities.is_empty();
    for candidate in scan_path_tokens(text) {
        if !entities.contains(&candidate) {
            entities.push(candidate);
        }
    }
    if entities.is_empty() {
        return None;
    }

    let lower = text.to_lowercase();
    let (complexity, complexity_found) = detect_complexity(&lower);
    let order_words_found = ["first", "then", "after", "before", "finally"]
        .iter()
        .any(|word| lower.contains(word));
    let tests = scan_test_names(text);

    let nodes: Vec<ValidatedTDGNode> = entities
        .iter()
        .enumerate()
        .map(|(index, qualified)| {
            let last = qualified.rsplit("::").next().unwrap_or(qualified);
            ValidatedTDGNode {
                node_id: u32::try_from(index).unwrap_or(u32::MAX),
                entity_name: last.to_string(),
                qualified_name: qualified.clone(),
                file_path: file_path_near(text, qualified),
                change_type: ChangeType::Fix,
                change_description: format!(
                    "Apply the planned fix to {qualified} as described in the extracted output"
                ),
                covering_tests: if index == 0 {
                    tests.clone()
                } else {
                    Vec::new()
                },
                estimated_complexity_score: 3,
                community_id: 0,
                is_database_entity: false,
                is_test_entity: qualified.split("::").any(|s| s.contains("test")),
                must_edit: true,
            }
        })
        .collect();

    let topological_order: Vec<u32> = (0..nodes.len())
        .map(|i| u32::try_from(i).unwrap_or(u32::MAX))
        .collect();
    let parallel_groups: Vec<Vec<u32>> = topological_order.iter().map(|id| vec![*id]).collect();
    let estimated_turns = u32::try_from(nodes.len() * 2 + 1).unwrap_or(u32::MAX);

    let mut confidence: f32 = 0.4;
    if complexity_found {
        confidence += 0.2;
    }
    if order_words_found {
        confidence += 0.2;
    }
    if json_pattern_found {
        confidence += 0.2;
    }

    let mut plan = ValidatedEditPlan::new(
        nodes,
        Vec::new(),
        parallel_groups,
        topological_order,
        complexity,
        expected_budget(complexity_label(complexity)).unwrap_or(35_000),
        false,
        estimated_turns,
    );
    plan.fallback_extraction_used = true;
    plan.fallback_confidence = confidence.min(1.0);
    Some(plan)
}

fn complexity_label(complexity: TaskComplexity) -> &'static str {
    match complexity {
        TaskComplexity::Simple => "Simple",
        TaskComplexity::Moderate => "Moderate",
        TaskComplexity::Complex => "Complex",
    }
}

/// Extract `"qualified_name": "…"` values in order of appearance.
fn qualified_name_values(text: &str) -> Vec<String> {
    const KEY: &str = "\"qualified_name\"";
    let mut values = Vec::new();
    let mut rest = text;
    while let Some(idx) = rest.find(KEY) {
        let after = &rest[idx + KEY.len()..];
        let Some(colon) = after.find(':') else { break };
        let tail = &after[colon + 1..];
        let Some(open) = tail.find('"') else { break };
        let Some(close_rel) = tail[open + 1..].find('"') else {
            break;
        };
        let value = &tail[open + 1..open + 1 + close_rel];
        if !value.is_empty() && is_qualified_candidate(value) {
            let owned = value.to_string();
            if !values.contains(&owned) {
                values.push(owned);
            }
        }
        rest = &tail[open + 1 + close_rel..];
    }
    values
}

/// Word-like tokens with their byte offsets.
fn scan_tokens(text: &str) -> Vec<(usize, String)> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut start = 0usize;
    for (index, ch) in text.char_indices() {
        if ch.is_alphanumeric() || matches!(ch, '_' | ':' | '/' | '.') {
            if current.is_empty() {
                start = index;
            }
            current.push(ch);
        } else if !current.is_empty() {
            tokens.push((start, std::mem::take(&mut current)));
        }
    }
    if !current.is_empty() {
        tokens.push((start, current));
    }
    tokens
}

fn is_qualified_candidate(token: &str) -> bool {
    // Sentence punctuation rides along on the last token of a sentence.
    let token = token.trim_end_matches('.');
    if token.contains('/') || token.contains('.') {
        return false;
    }
    let segments: Vec<&str> = token.split("::").collect();
    segments.len() >= 2
        && segments.iter().all(|seg| {
            !seg.is_empty()
                && seg
                    .chars()
                    .next()
                    .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        })
        && !segments
            .iter()
            .any(|seg| *seg == "tests" || seg.starts_with("test"))
}

fn scan_path_tokens(text: &str) -> Vec<String> {
    scan_tokens(text)
        .into_iter()
        .map(|(_, token)| token.trim_end_matches('.').to_string())
        .filter(|token| is_qualified_candidate(token))
        .collect()
}

fn scan_test_names(text: &str) -> Vec<String> {
    let mut tests = Vec::new();
    for (_, token) in scan_tokens(text) {
        let is_test = !token.contains('/')
            && (token.contains("::test")
                || token
                    .rsplit("::")
                    .next()
                    .is_some_and(|last| last.starts_with("test_")));
        if is_test && !tests.contains(&token) {
            tests.push(token);
        }
        if tests.len() >= 8 {
            break;
        }
    }
    tests
}

fn detect_complexity(lower: &str) -> (TaskComplexity, bool) {
    const KEYWORDS: [(&str, TaskComplexity); 6] = [
        ("straightforward", TaskComplexity::Simple),
        ("extensive", TaskComplexity::Complex),
        ("moderate", TaskComplexity::Moderate),
        ("complex", TaskComplexity::Complex),
        ("simple", TaskComplexity::Simple),
        ("major", TaskComplexity::Complex),
    ];
    let mut best: Option<(usize, TaskComplexity)> = None;
    for (keyword, level) in KEYWORDS {
        if let Some(pos) = lower.find(keyword) {
            if best.is_none_or(|(best_pos, _)| pos < best_pos) {
                best = Some((pos, level));
            }
        }
    }
    best.map_or((TaskComplexity::Moderate, false), |(_, level)| {
        (level, true)
    })
}

fn file_path_near(text: &str, qualified: &str) -> String {
    if let Some(pos) = text.find(qualified) {
        let end = (pos + 240).min(text.len());
        let window = &text[pos..end];
        for (_, token) in scan_tokens(window) {
            if token.contains('/')
                && (token.ends_with(".rs")
                    || token.ends_with(".py")
                    || token.ends_with(".ts")
                    || token.ends_with(".js")
                    || token.ends_with(".go"))
            {
                return token;
            }
        }
    }
    let last = qualified.rsplit("::").next().unwrap_or("unknown");
    format!("src/{}.rs", last.to_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_entities_from_free_text() {
        let text = "First fix auth::token::validate in src/auth/token.rs, \
                    then update api::middleware::authenticate. \
                    This is a simple change; test_validate_expiry covers it.";
        let plan = extract_plan(text).expect("plan recovered");
        assert_eq!(plan.nodes.len(), 2);
        assert_eq!(plan.nodes[0].qualified_name, "auth::token::validate");
        assert_eq!(plan.nodes[0].file_path, "src/auth/token.rs");
        assert_eq!(plan.complexity, TaskComplexity::Simple);
        assert_eq!(plan.token_budget, 15_000);
        assert!(plan.fallback_extraction_used);
        assert!(plan.fallback_confidence > 0.0);
        assert_eq!(plan.topological_order, vec![0, 1]);
    }

    #[test]
    fn returns_none_without_entities() {
        assert!(extract_plan("nothing to see here, just prose").is_none());
    }
}
