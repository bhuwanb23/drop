//! PEVG signal extraction (Phase 4.2): pure functions mapping the
//! pre-fetched action-trace window to weighted forward/backward
//! signals and the resulting [`PevgEstimate`]. No DB access — the
//! runner prefetched at most 20 rows into `SIMContext`.
//!
//! Adaptations vs the guide taxonomy (data-bound): per-test
//! regression/first-pass detection uses `run_tests` pass/fail count
//! deltas (the output preview carries `pass_count`/`fail_count`);
//! entity-revert detection compares edit `new_text` against earlier
//! `old_text` values within the window; exact-repeat detection is
//! window-scoped rather than node-scoped.

use std::collections::{HashMap, HashSet};

use serde_json::Value;

use super::pevg::{pevg_formula_weighted, BackwardSignal, ForwardSignal, PevgConfig, PevgEstimate};
use super::types::{SIMContext, TraceRecent};

/// Latest turn present in the recent window. SIM runs before the
/// current turn's model call, so this is normally the previous turn —
/// the one FLAE classifies and the streak updates from.
pub fn latest_turn(recent: &[TraceRecent]) -> Option<u32> {
    recent.iter().map(|r| r.turn).max()
}

/// Parsed `run_tests` counts from a tool output preview.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TestCounts {
    pub pass: u32,
    pub fail: u32,
}

/// Parse `pass_count`/`fail_count` from a `run_tests` output JSON
/// preview (keys verified against the tool impl). `None` when the
/// preview is not such an object.
pub fn parse_test_counts(output: &str) -> Option<TestCounts> {
    let value: Value = serde_json::from_str(output).ok()?;
    let pass = value.get("pass_count")?.as_u64()? as u32;
    let fail = value
        .get("fail_count")
        .and_then(|v| v.as_u64())
        .unwrap_or(0) as u32;
    Some(TestCounts { pass, fail })
}

#[derive(Default)]
struct Tally {
    forward: Vec<(ForwardSignal, u32)>,
    backward: Vec<BackwardSignal>,
}

impl Tally {
    fn fwd(&mut self, signal: ForwardSignal, turn: u32) {
        self.forward.push((signal, turn));
    }

    fn bwd(&mut self, signal: BackwardSignal) {
        self.backward.push(signal);
    }

    fn forward_weight(&self) -> f32 {
        self.forward.iter().map(|(s, _)| s.weight()).sum()
    }

    fn backward_weight(&self) -> f32 {
        self.backward.iter().map(|s| s.weight()).sum()
    }

    fn forward_this_turn(&self, latest: Option<u32>) -> bool {
        latest.is_some_and(|t| self.forward.iter().any(|(_, turn)| *turn == t))
    }
}

fn dominant_by_weight<T: Copy>(items: &[T], weight: impl Fn(T) -> f32) -> Option<T> {
    let mut best: Option<(T, f32)> = None;
    for &item in items {
        if best.is_none_or(|(_, w)| weight(item) > w) {
            best = Some((item, weight(item)));
        }
    }
    best.map(|(item, _)| item)
}

fn extract(ctx: &SIMContext<'_>, cfg: &PevgConfig) -> Tally {
    let mut tally = Tally::default();
    let window_start = ctx.turn_number.saturating_sub(cfg.window_turns);
    let edited_paths: HashSet<&str> = ctx
        .session_edited_files
        .iter()
        .map(String::as_str)
        .collect();
    let mut window_edited: HashSet<String> = HashSet::new();
    let mut failed_edit_paths: HashSet<String> = HashSet::new();
    let mut old_texts_by_path: HashMap<String, Vec<String>> = HashMap::new();
    let mut seen_calls: HashSet<(String, String)> = HashSet::new();
    let mut prev_counts: Option<TestCounts> = None;
    let mut prev_run_success: Option<bool> = None;
    let mut seen_run_success = false;
    let mut edits_since_prev_run = false;
    let mut prev_command_success: Option<bool> = None;

    for row in ctx.action_trace_recent {
        if row.turn < window_start {
            continue;
        }
        match row.action_type.as_str() {
            "TOOL_CALL" => {
                if let (Some(name), Some(input)) = (&row.tool_name, &row.tool_input) {
                    if !seen_calls.insert((name.clone(), input.clone())) {
                        tally.bwd(BackwardSignal::SameExactToolCall);
                    }
                }
            }
            "TOOL_RESULT" => match row.tool_name.as_deref() {
                Some("edit_file") | Some("create_file") => {
                    let input: Value = row
                        .tool_input
                        .as_deref()
                        .and_then(|s| serde_json::from_str(s).ok())
                        .unwrap_or(Value::Null);
                    let path = input
                        .get("path")
                        .and_then(Value::as_str)
                        .map(str::to_string);
                    match row.success {
                        Some(true) => {
                            let reverted =
                                match (&path, input.get("new_text").and_then(Value::as_str)) {
                                    (Some(p), Some(new_text)) => old_texts_by_path
                                        .get(p)
                                        .is_some_and(|olds| olds.iter().any(|o| o == new_text)),
                                    _ => false,
                                };
                            if reverted {
                                tally.bwd(BackwardSignal::EntityReverted);
                            } else if let Some(p) = &path {
                                if failed_edit_paths.contains(p) {
                                    tally.fwd(ForwardSignal::EntityReEditedSuccessfully, row.turn);
                                } else if !edited_paths.contains(p.as_str())
                                    && !window_edited.contains(p)
                                {
                                    tally.fwd(ForwardSignal::NewEntityEdited, row.turn);
                                }
                            }
                            if let Some(p) = &path {
                                window_edited.insert(p.clone());
                                edits_since_prev_run = true;
                                if let Some(old) = input.get("old_text").and_then(Value::as_str) {
                                    old_texts_by_path
                                        .entry(p.clone())
                                        .or_default()
                                        .push(old.to_string());
                                }
                            }
                        }
                        Some(false) => {
                            tally.bwd(BackwardSignal::EditFileRfeeFailure);
                            if let Some(p) = &path {
                                failed_edit_paths.insert(p.clone());
                            }
                        }
                        None => {}
                    }
                }
                Some("run_tests") => {
                    let counts = row.output.as_deref().and_then(parse_test_counts);
                    match counts {
                        Some(c) => {
                            if let Some(prev) = prev_counts {
                                if c.pass > prev.pass {
                                    tally.fwd(ForwardSignal::VfepLayerAdvanced, row.turn);
                                    if c.fail < prev.fail && edits_since_prev_run {
                                        tally.fwd(ForwardSignal::NewTestRegressionFixed, row.turn);
                                    }
                                }
                                if c.fail > prev.fail {
                                    tally.bwd(BackwardSignal::NewRegressionIntroduced);
                                }
                            } else if row.success == Some(true) && c.fail == 0 {
                                tally.fwd(ForwardSignal::VfepLayerFirstPass, row.turn);
                            }
                            prev_counts = Some(c);
                        }
                        None => match row.success {
                            Some(true) => {
                                if !seen_run_success {
                                    tally.fwd(ForwardSignal::VfepLayerFirstPass, row.turn);
                                } else if prev_run_success == Some(false) {
                                    tally.fwd(ForwardSignal::VfepLayerAdvanced, row.turn);
                                }
                            }
                            Some(false) => {
                                if prev_run_success == Some(true) {
                                    tally.bwd(BackwardSignal::NewRegressionIntroduced);
                                }
                            }
                            None => {}
                        },
                    }
                    if row.success == Some(true) {
                        seen_run_success = true;
                    }
                    prev_run_success = row.success;
                    edits_since_prev_run = false;
                }
                Some("run_command") => {
                    if row.success == Some(false) && prev_command_success == Some(true) {
                        tally.bwd(BackwardSignal::CompileErrorIntroduced);
                    }
                    if row.success.is_some() {
                        prev_command_success = row.success;
                    }
                }
                _ => {}
            },
            "NODE_COMPLETION_DETECTED" => tally.fwd(ForwardSignal::TdgNodeMarkedComplete, row.turn),
            "SIM_CHECK" => {
                if row.sim_check.as_deref() == Some("MLLD")
                    && row.sim_verdict.as_deref() == Some("BLOCK")
                {
                    tally.bwd(BackwardSignal::SimBlockFired);
                }
            }
            _ => {}
        }
    }
    tally
}

/// Compute this turn's PEVG estimate from the context window.
pub fn estimate(ctx: &SIMContext<'_>, cfg: &PevgConfig) -> PevgEstimate {
    let tally = extract(ctx, cfg);
    let budget = ctx.budget_tracker;
    let ratio = if budget.task_budget == 0 {
        1.0
    } else {
        (budget.tokens_used as f32 / budget.task_budget as f32).clamp(0.0, 1.0)
    };
    let forward_weight = tally.forward_weight();
    let backward_weight = tally.backward_weight();
    let streak = ctx.consecutive_no_progress_turns;
    let score = pevg_formula_weighted(forward_weight, backward_weight, ratio, streak);
    let window_start = ctx.turn_number.saturating_sub(cfg.window_turns);
    let window_turns = ctx
        .action_trace_recent
        .iter()
        .filter(|r| r.turn >= window_start)
        .map(|r| r.turn)
        .collect::<HashSet<u32>>()
        .len() as u32;
    let prev_score = ctx.last_pevg_result.as_ref().map(|p| p.score);
    let forward_kinds: Vec<ForwardSignal> = tally.forward.iter().map(|(s, _)| *s).collect();
    PevgEstimate {
        score,
        state: cfg.state_for(score),
        forward_signals: tally.forward.len() as u32,
        forward_signal_weight: forward_weight,
        backward_signals: tally.backward.len() as u32,
        backward_signal_weight: backward_weight,
        budget_consumption_ratio: ratio,
        consecutive_no_progress_turns: streak,
        dominant_forward_signal: dominant_by_weight(&forward_kinds, |s| s.weight()),
        dominant_backward_signal: dominant_by_weight(&tally.backward, |s| s.weight()),
        window_turns,
        is_trending_up: prev_score.is_some_and(|p| score > p),
        is_trending_down: prev_score.is_some_and(|p| p - score > 0.1),
        forward_this_turn: tally.forward_this_turn(latest_turn(ctx.action_trace_recent)),
    }
}
