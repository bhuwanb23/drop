//! Layer-4 search similarity + oscillation patterns (Phase 4.6,
//! split from `mlld_detect` for size): query clustering (cosine
//! over the ctx embedding cache, lexical fallback) and the three
//! oscillation shapes over the loop window.

use std::collections::{HashMap, HashSet};

use super::anchor_text::DriftSeverity;
use super::mlld_detect::Finding;
use super::types::{SIMContext, ToolCallRecord};

fn short(hash: &str) -> &str {
    hash.get(..8).unwrap_or(hash)
}

fn content_words(text: &str) -> HashSet<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.len() > 3)
        .map(|w| w.to_lowercase())
        .collect()
}

fn cosine(a: &[f32], b: &[f32]) -> f32 {
    let mut dot = 0.0f32;
    let mut na = 0.0f32;
    let mut nb = 0.0f32;
    for (x, y) in a.iter().zip(b) {
        dot += x * y;
        na += x * x;
        nb += y * y;
    }
    if na == 0.0 || nb == 0.0 {
        0.0
    } else {
        dot / (na.sqrt() * nb.sqrt())
    }
}

/// Queries are similar when cached cosine > 0.85, else lexical
/// Jaccard ≥ 0.5 over content words.
fn queries_similar(ctx: &SIMContext<'_>, a: &str, b: &str) -> bool {
    if a == b {
        return true;
    }
    if let (Some(va), Some(vb)) = (ctx.embedding_cache.get(a), ctx.embedding_cache.get(b)) {
        return cosine(va, vb) > 0.85;
    }
    let wa = content_words(a);
    let wb = content_words(b);
    if wa.is_empty() || wb.is_empty() {
        return false;
    }
    let shared = wa.intersection(&wb).count() as f32;
    let union = wa.union(&wb).count() as f32;
    shared / union >= 0.5
}

/// Greedy clusters over search records (window order preserved).
pub(crate) fn search_clusters(ctx: &SIMContext<'_>, window: &[ToolCallRecord]) -> Vec<Vec<usize>> {
    let searches: Vec<usize> = window
        .iter()
        .enumerate()
        .filter(|(_, r)| r.tool_name == "search_code" && r.query.is_some())
        .map(|(i, _)| i)
        .collect();
    let mut clusters: Vec<Vec<usize>> = Vec::new();
    for idx in searches {
        let query = window[idx].query.as_deref().unwrap_or("");
        let mut placed = false;
        for cluster in &mut clusters {
            let rep = window[cluster[0]].query.as_deref().unwrap_or("");
            if queries_similar(ctx, query, rep) {
                cluster.push(idx);
                placed = true;
                break;
            }
        }
        if !placed {
            clusters.push(vec![idx]);
        }
    }
    clusters
}

pub(crate) fn semantic_searches(
    window: &[ToolCallRecord],
    clusters: &[Vec<usize>],
    out: &mut Vec<Finding>,
) {
    for cluster in clusters {
        let count = cluster.len();
        if count < 3 {
            continue;
        }
        let query = window[cluster[0]].query.clone().unwrap_or_default();
        out.push(Finding {
            severity: if count >= 5 {
                DriftSeverity::Medium
            } else {
                DriftSeverity::Low
            },
            pattern: "semantic search repeat",
            hint: format!(
                "Loop: similar searches ran {count} times (latest: \
                 \"{query}\"). Search once with the terms returned, \
                 then act on the results instead of re-querying.",
            ),
            edit_revert: false,
        });
    }
}

/// The three oscillation patterns (guide §Patterns 1–3).
pub(crate) fn oscillations(
    _ctx: &SIMContext<'_>,
    window: &[ToolCallRecord],
    clusters: &[Vec<usize>],
    out: &mut Vec<Finding>,
) {
    // P1: failing-test sets cycle A … B … A without improvement.
    let runs: Vec<&ToolCallRecord> = window
        .iter()
        .filter(|r| r.tool_name == "run_tests" && !r.fail_set.is_empty())
        .collect();
    'p1: for k in 2..runs.len() {
        for i in 0..k - 1 {
            if runs[k].fail_set.len() < runs[i].fail_set.len() {
                continue; // improving count — not oscillation here
            }
            let same_outer = {
                let a: HashSet<&str> = runs[i].fail_set.iter().map(String::as_str).collect();
                let b: HashSet<&str> = runs[k].fail_set.iter().map(String::as_str).collect();
                a == b
            };
            if !same_outer {
                continue;
            }
            let middle_differs = (i + 1..k).any(|j| runs[j].fail_set != runs[i].fail_set);
            if !middle_differs {
                continue;
            }
            out.push(Finding {
                severity: DriftSeverity::Medium,
                pattern: "test oscillation",
                hint: format!(
                    "Loop: the same tests keep failing in a cycle \
                     ({:?} → … → {:?}). Stop editing speculatively: \
                     read one failing assertion fully, fix its root \
                     cause, then re-run.",
                    runs[i].fail_set.join(", "),
                    runs[k].fail_set.join(", "),
                ),
                edit_revert: false,
            });
            break 'p1;
        }
    }

    // P2: an edit's content reverts to an earlier version after a
    // different version intervened (per file).
    let mut by_path: HashMap<&str, Vec<&ToolCallRecord>> = HashMap::new();
    for record in window {
        if record.tool_name == "edit_file" && record.content_hash.is_some() {
            if let Some(path) = record.path.as_deref() {
                by_path.entry(path).or_default().push(record);
            }
        }
    }
    for (path, edits) in &by_path {
        let hashes: Vec<&str> = edits
            .iter()
            .filter_map(|e| e.content_hash.as_deref())
            .collect();
        for k in 2..hashes.len() {
            if let Some(i) = hashes[..k].iter().position(|h| *h == hashes[k]) {
                if hashes[i + 1..k].iter().any(|h| *h != hashes[k]) {
                    out.push(Finding {
                        severity: DriftSeverity::High,
                        pattern: "edit-revert oscillation",
                        hint: format!(
                            "Loop: edits to {path} are oscillating — \
                             content {} reverted after {} intervened. \
                             Call get_file('{path}', full=true) once, \
                             decide which version is correct, and \
                             apply it deliberately instead of flipping.",
                            short(hashes[i]),
                            short(hashes[i + 1]),
                        ),
                        edit_revert: true,
                    });
                    break;
                }
            }
        }
    }

    // P3: search → edit + failing test → same search again.
    for cluster in clusters {
        if cluster.len() < 2 {
            continue;
        }
        let (first, last) = (cluster[0], cluster[cluster.len() - 1]);
        let cycled = window.iter().enumerate().any(|(i, r)| {
            i > first && i < last && (r.tool_name == "edit_file" || r.tool_name == "create_file")
        }) && window.iter().enumerate().any(|(i, r)| {
            i > first && i < last && r.tool_name == "run_tests" && !r.fail_set.is_empty()
        });
        if cycled {
            out.push(Finding {
                severity: DriftSeverity::Low,
                pattern: "search oscillation",
                hint: format!(
                    "Loop: the same search returned after an edit and \
                     failing tests (\"{}\"). Act on the original \
                     results instead of searching again.",
                    window[first].query.clone().unwrap_or_default(),
                ),
                edit_revert: false,
            });
            break;
        }
    }
}
