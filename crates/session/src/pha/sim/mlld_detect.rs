//! Layer-4 loop detection (Phase 4.6): pure detection over the ctx
//! loop window (10 EXECUTE turns of tool calls with evidence
//! hashes). Corrects *repetition* — exact repeats, semantically
//! equivalent repeated reads/searches, and three oscillation
//! shapes — while never flagging the healthy Edit→Test cycle.
//!
//! Pipeline: protection gate → pattern findings (each with a base
//! severity) → adjustment ladder (PEVG sensitivity, then
//! consecutive-loop-turns escalation) → verdict. The `loop_signal`
//! sidecar carries the *pre-suppression* aggregate severity so the
//! loop can count LOW findings that stay invisible Passes.

use std::collections::HashMap;

use agent_core::types::TDGNode;

use super::anchor_text::DriftSeverity;
use super::mlld::MlldConfig;
use super::pevg::PevgState;
use super::types::{
    CheckOutcome, CheckResult, FailureLayer, LoopSignal, SIMAction, SIMContext, ToolCallRecord,
};

/// One detected loop pattern with its base severity and a
/// corrective hint for the model.
pub(crate) struct Finding {
    pub(crate) severity: DriftSeverity,
    pub(crate) pattern: &'static str,
    pub(crate) hint: String,
    pub(crate) edit_revert: bool,
}

fn down(sev: DriftSeverity) -> Option<DriftSeverity> {
    match sev {
        DriftSeverity::Low => None,
        DriftSeverity::Medium => Some(DriftSeverity::Low),
        DriftSeverity::High => Some(DriftSeverity::Medium),
        DriftSeverity::Critical => Some(DriftSeverity::High),
    }
}

fn shift(sev: DriftSeverity, delta: i32) -> Option<DriftSeverity> {
    let rank = match sev {
        DriftSeverity::Low => 0,
        DriftSeverity::Medium => 1,
        DriftSeverity::High => 2,
        DriftSeverity::Critical => 3,
    };
    let next = rank + delta;
    if next < 0 {
        None
    } else {
        Some(match next.min(3) {
            0 => DriftSeverity::Low,
            1 => DriftSeverity::Medium,
            2 => DriftSeverity::High,
            _ => DriftSeverity::Critical,
        })
    }
}

pub fn evaluate(ctx: &SIMContext<'_>, cfg: MlldConfig) -> CheckResult {
    evaluate_full(ctx, cfg).result
}

pub fn evaluate_full(ctx: &SIMContext<'_>, _cfg: MlldConfig) -> CheckOutcome {
    let window = ctx.loop_window;
    let pass = |signal: Option<LoopSignal>| CheckOutcome {
        result: CheckResult::Pass,
        pevg: None,
        attribution: None,
        loop_signal: signal,
    };
    if window.is_empty() || is_healthy_edit_test_cycle(ctx, window) {
        return pass(None);
    }
    let mut findings: Vec<Finding> = Vec::new();
    exact_repeats(ctx, window, &mut findings);
    semantic_entities(ctx, window, &mut findings);
    let clusters = super::mlld_search::search_clusters(ctx, window);
    super::mlld_search::semantic_searches(window, &clusters, &mut findings);
    super::mlld_search::oscillations(ctx, window, &clusters, &mut findings);
    let Some(base) = findings.iter().map(|f| f.severity).max() else {
        return pass(None);
    };
    let edit_revert = findings.iter().any(|f| f.edit_revert);
    let signal = Some(LoopSignal {
        severity: base,
        edit_revert,
    });
    // Adjustment ladder: PEVG sensitivity, then consecutive streak.
    let pevg_adj = match ctx.last_pevg_result.as_ref().map(|p| p.state) {
        Some(PevgState::Stalled) => 1,
        Some(PevgState::Healthy) => -1,
        _ => 0,
    };
    let streak = u32::from(ctx.consecutive_loop_turns) + 1;
    let streak_adj = if streak >= 5 {
        2
    } else if streak >= 3 {
        1
    } else {
        0
    };
    let effective = shift(base, pevg_adj + streak_adj);
    let Some(top) = findings.iter().max_by_key(|f| f.severity) else {
        return pass(signal);
    };
    let patterns: Vec<&str> = {
        let mut seen: Vec<&str> = Vec::new();
        for f in &findings {
            if !seen.contains(&f.pattern) {
                seen.push(f.pattern);
            }
        }
        seen
    };
    match effective {
        None | Some(DriftSeverity::Low) => pass(signal),
        Some(DriftSeverity::Medium) => CheckOutcome {
            result: CheckResult::Warn {
                message: format!("loop detected — {}: {}", patterns.join(", "), top.hint),
                action_taken: SIMAction::InjectedCorrectionHint(top.hint.clone()),
            },
            pevg: None,
            attribution: None,
            loop_signal: signal,
        },
        Some(DriftSeverity::High | DriftSeverity::Critical) => CheckOutcome {
            result: CheckResult::Block {
                reason: format!("loop blocked ({})", top.pattern),
                instruction: Some(format!(
                    "Loop detected ({}, {}): {}. Stop repeating the same \
                     calls; read the current file state once, make the \
                     next concrete change, and verify with run_tests.",
                    patterns.join(", "),
                    base.label(),
                    top.hint
                )),
            },
            pevg: None,
            attribution: None,
            loop_signal: signal,
        },
    }
}

/// Healthy Edit→Test cycle protection (guide §Test 1): an
/// edit/create followed by run_tests within 2 turns, with varying
/// edit content, while progress is being made, is iteration — not
/// a loop. True → no findings at all this turn.
fn is_healthy_edit_test_cycle(ctx: &SIMContext<'_>, window: &[ToolCallRecord]) -> bool {
    if ctx.consecutive_no_progress_turns >= 5 {
        return false;
    }
    let Some(last_turn) = window.iter().map(|r| r.turn_number).max() else {
        return false;
    };
    let slice: Vec<&ToolCallRecord> = window
        .iter()
        .filter(|r| r.turn_number + 4 >= last_turn)
        .collect();
    let is_edit = |r: &ToolCallRecord| r.tool_name == "edit_file" || r.tool_name == "create_file";
    if !slice.iter().any(|r| is_edit(r)) || !slice.iter().any(|r| r.tool_name == "run_tests") {
        return false;
    }
    // Identical-content repeated edits are the loop, not iteration.
    let hashes: Vec<&str> = slice
        .iter()
        .filter(|r| is_edit(r))
        .filter_map(|r| r.content_hash.as_deref())
        .collect();
    if hashes.len() > 1 && hashes.iter().all(|h| *h == hashes[0]) {
        return false;
    }
    let test_turns: Vec<u32> = slice
        .iter()
        .filter(|r| r.tool_name == "run_tests")
        .map(|r| r.turn_number)
        .collect();
    let last_idx = window.len() - 1;
    for (i, record) in window.iter().enumerate() {
        if !is_edit(record) {
            continue;
        }
        if i == last_idx {
            continue; // trailing edit: test has not had a chance yet
        }
        let followed = test_turns
            .iter()
            .any(|t| *t >= record.turn_number && *t <= record.turn_number + 2);
        if !followed {
            return false;
        }
    }
    true
}

/// Exact repeats: same (tool, arguments hash, result hash) ≥3 →
/// MEDIUM, ≥5 → HIGH. `run_tests` excluded (protection + Pattern 1
/// own that space). LAYER_4 attribution softens run_command.
fn exact_repeats(ctx: &SIMContext<'_>, window: &[ToolCallRecord], out: &mut Vec<Finding>) {
    let mut groups: HashMap<(&str, &str, Option<&str>), (usize, &ToolCallRecord)> = HashMap::new();
    for record in window {
        if record.tool_name == "run_tests" {
            continue;
        }
        let key = (
            record.tool_name.as_str(),
            record.arguments_hash.as_str(),
            record.result_hash.as_deref(),
        );
        let entry = groups.entry(key).or_insert((0, record));
        entry.0 += 1;
    }
    for ((tool, ..), (count, record)) in groups {
        if count < 3 {
            continue;
        }
        let mut sev = if count >= 5 {
            DriftSeverity::High
        } else {
            DriftSeverity::Medium
        };
        if tool == "run_command" && ctx.last_attribution == Some(FailureLayer::Layer4) {
            sev = down(sev).unwrap_or(DriftSeverity::Low);
        }
        out.push(Finding {
            severity: sev,
            pattern: "exact repeat",
            hint: format!(
                "Loop: `{tool}` with the same arguments ran {count} times \
                 with identical results ({}). The result will not change \
                 — read the state you already have and act differently.",
                record.input_preview
            ),
            edit_revert: false,
        });
    }
}

fn entity_matches(node: &TDGNode, given: &str) -> bool {
    let g = given.trim();
    if g.is_empty() {
        return false;
    }
    if g == node.qualified_name || g == node.entity_name {
        return true;
    }
    let suffix = node.qualified_name.rsplit("::").next().unwrap_or("");
    g == suffix || node.qualified_name.ends_with(&format!("::{g}"))
}

/// Resolve a `get_entity` argument to a plan node's qualified name
/// (first match); falls back to the raw argument.
fn resolve_entity<'a>(ctx: &SIMContext<'a>, given: &str) -> String {
    ctx.task_plan
        .nodes
        .iter()
        .find(|n| entity_matches(n, given))
        .map(|n| {
            if n.qualified_name.is_empty() {
                n.entity_name.clone()
            } else {
                n.qualified_name.clone()
            }
        })
        .unwrap_or_else(|| given.to_string())
}

/// Semantic entity repeats: differently-spelled reads of the same
/// entity (and cross-tool get_file reads of its file) group
/// together. ≥3 → LOW, ≥5 → MEDIUM; LAYER_3 attribution softens.
fn semantic_entities(ctx: &SIMContext<'_>, window: &[ToolCallRecord], out: &mut Vec<Finding>) {
    let mut groups: HashMap<String, usize> = HashMap::new();
    let mut node_file: HashMap<String, String> = HashMap::new();
    for record in window {
        if record.tool_name == "get_entity" {
            let Some(given) = record.entity_name.as_deref() else {
                continue;
            };
            let resolved = resolve_entity(ctx, given);
            *groups.entry(resolved.clone()).or_insert(0) += 1;
            if let Some(node) = ctx
                .task_plan
                .nodes
                .iter()
                .find(|n| entity_matches(n, given))
            {
                node_file.insert(
                    resolved,
                    node.file_path.display().to_string().replace('\\', "/"),
                );
            }
        }
    }
    // Cross-tool: get_file(path) joins the group of the entity
    // living in that file (guide Test 5 shapes).
    for record in window {
        if record.tool_name != "get_file" {
            continue;
        }
        let Some(path) = record.path.as_deref() else {
            continue;
        };
        if let Some((entity, _)) = node_file.iter().find(|(_, f)| f.as_str() == path) {
            if let Some(count) = groups.get_mut(entity) {
                *count += 1;
            }
        }
    }
    for (entity, count) in groups {
        if count < 3 {
            continue;
        }
        let mut sev = if count >= 5 {
            DriftSeverity::Medium
        } else {
            DriftSeverity::Low
        };
        if ctx.last_attribution == Some(FailureLayer::Layer3) {
            sev = down(sev).unwrap_or(DriftSeverity::Low);
            if sev == DriftSeverity::Low && count < 5 {
                // Suppressed entirely: re-reading while lost is
                // Layer 3's domain, not a loop finding yet.
                continue;
            }
        }
        out.push(Finding {
            severity: sev,
            pattern: "semantic entity repeat",
            hint: format!(
                "Loop: you have read `{entity}` {count} times already. \
                 Use get_entity(\"{entity}\", include_body=true) once and \
                 act on that body — re-reading variants of the same name \
                 will not change it.",
            ),
            edit_revert: false,
        });
    }
}
