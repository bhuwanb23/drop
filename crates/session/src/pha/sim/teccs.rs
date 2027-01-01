//! SIM Layer 1 — TECCS (Termination-Checkpoint-Continuation
//! System) (4.3): decides when the previous turn's state is worth
//! preserving durably (git commit + SQLite checkpoint, executed
//! by the loop on a `Checkpoint` verdict) and detects frozen
//! solutions (all covering tests pass, agent keeps iterating).
//!
//! The check is pure: it reads the *previous* turn's PEVG (the
//! runner rebinds this turn's estimate only after Layer 2), test
//! results and trace window from `SIMContext`, and carries no IO.
//! All writes happen in the loop's Step 3.5 Checkpoint arm,
//! outside the SIM millisecond budget.

use agent_core::config::PhasesConfig;
use agent_core::types::{NodeId, Phase, TDGNode};

use super::signals::latest_turn;
use super::types::{
    CheckResult, CheckpointTrigger, FailureLayer, SIMAction, SIMCheck, SIMContext,
    FROZEN_SOLUTION_HINT,
};

/// TECCS thresholds from `[phases]` (guide defaults).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TeccsConfig {
    /// Interval trigger: checkpoint at least every N turns.
    pub interval_turns: u8,
    /// Cooldown: minimum turns between checkpoints (Trigger 2
    /// first-all-tests-pass overrides it).
    pub min_interval_turns: u8,
    /// Spike trigger: previous-turn PEVG at/above this, with a
    /// rise of at least 0.2 over the turn before that.
    pub high_pevg_threshold: f32,
}

impl Default for TeccsConfig {
    fn default() -> Self {
        Self {
            interval_turns: 3,
            min_interval_turns: 1,
            high_pevg_threshold: 0.80,
        }
    }
}

impl TeccsConfig {
    pub fn from_phases(phases: &PhasesConfig) -> Self {
        Self {
            interval_turns: phases.checkpoint_interval_turns,
            min_interval_turns: phases.checkpoint_min_interval_turns,
            high_pevg_threshold: phases.checkpoint_high_pevg_threshold,
        }
    }
}

/// Structural/deletion/uncertainty keywords marking the next
/// turn as risky (guide Trigger 4). Substring scan, no regex dep.
const RISK_KEYWORDS: [&str; 24] = [
    "refactor",
    "restructure",
    "reorganize",
    "rewrite",
    "rename",
    "move",
    "extract",
    "inline",
    "consolidate",
    "merge",
    "split",
    "remove",
    "delete",
    "drop",
    "eliminate",
    "clean up",
    "clean out",
    "not sure",
    "might break",
    "could break",
    "careful",
    "risky",
    "dangerous",
    "might affect",
];

/// PEVG rise required (with the threshold) for a spike checkpoint.
const SPIKE_MIN_RISE: f32 = 0.2;

/// Layer 1 check (4.3). Pure: the loop executes the actual
/// git/SQLite writes on a `Checkpoint` verdict.
#[derive(Default)]
pub struct TECCSCheck {
    cfg: TeccsConfig,
}

impl TECCSCheck {
    pub fn new(cfg: TeccsConfig) -> Self {
        Self { cfg }
    }
}

impl SIMCheck for TECCSCheck {
    fn check(&self, ctx: &SIMContext<'_>) -> CheckResult {
        evaluate(ctx, &self.cfg)
    }

    fn layer_number(&self) -> u8 {
        1
    }

    fn name(&self) -> &str {
        "TECCS"
    }

    fn is_applicable(&self, ctx: &SIMContext<'_>) -> bool {
        ctx.current_phase == Phase::Execute
    }
}

fn current_node<'a>(ctx: &SIMContext<'a>) -> Option<&'a TDGNode> {
    let node_id = ctx
        .task_plan
        .topological_order
        .get(ctx.current_node_index)?;
    ctx.task_plan.nodes.iter().find(|n| n.node_id == *node_id)
}

fn node_name(node: &TDGNode) -> &str {
    if node.qualified_name.is_empty() {
        &node.entity_name
    } else {
        &node.qualified_name
    }
}

/// `(pass_count, all_pass)` for `node_id` from the latest results.
fn test_status(ctx: &SIMContext<'_>, node_id: &NodeId) -> (u32, bool) {
    match ctx.last_test_results.get(node_id) {
        Some(r) => (r.pass_count, r.fail_count == 0 && r.pass_count >= 1),
        None => (0, false),
    }
}

fn normalize_path(path: &str) -> String {
    path.trim().trim_start_matches("./").replace('\\', "/")
}

fn edit_applied(ctx: &SIMContext<'_>, node: &TDGNode) -> bool {
    let file = normalize_path(&node.file_path.display().to_string());
    ctx.session_edited_files
        .iter()
        .any(|f| normalize_path(f) == file)
}

fn task_complete_called_last_turn(ctx: &SIMContext<'_>) -> bool {
    let Some(latest) = latest_turn(ctx.action_trace_recent) else {
        return false;
    };
    ctx.action_trace_recent
        .iter()
        .any(|r| r.turn == latest && r.tool_name.as_deref() == Some("task_complete"))
}

fn risk_description(ctx: &SIMContext<'_>) -> Option<String> {
    if ctx.last_attribution == Some(FailureLayer::Layer3) {
        return Some("LAYER_3 context failure last turn".to_string());
    }
    let response = ctx.last_model_response?.to_lowercase();
    RISK_KEYWORDS
        .iter()
        .find(|kw| response.contains(**kw))
        .map(|kw| format!("\"{kw}\" keyword in response"))
}

fn evaluate(ctx: &SIMContext<'_>, cfg: &TeccsConfig) -> CheckResult {
    // 4.6: Layer 4's one-shot edit-revert request bypasses the
    // cooldown gate entirely (the loop cleared the flag after
    // this turn regardless of outcome).
    if ctx.teccs_trigger_requested {
        return CheckResult::Checkpoint {
            description: "Layer 4 edit-revert oscillation".to_string(),
            trigger: CheckpointTrigger::RequestedByLayer4,
            frozen_solution_detected: false,
        };
    }
    let node = current_node(ctx);
    let (pass_count, all_pass) = match node {
        Some(n) => test_status(ctx, &n.node_id),
        None => (0, false),
    };
    let ever_passed = ctx
        .node_ever_had_all_tests_pass
        .get(ctx.current_node_index)
        .copied()
        .unwrap_or(false);
    let is_first_pass = all_pass && !ever_passed;

    let prev_pevg = ctx.last_pevg_result.as_ref().map_or(0.0, |p| p.score);
    let prev_prev_pevg = ctx.second_to_last_pevg_score.unwrap_or(0.0);
    let spike =
        prev_pevg >= cfg.high_pevg_threshold && prev_pevg - prev_prev_pevg >= SPIKE_MIN_RISE;
    let turns_since = ctx.turn_number.saturating_sub(ctx.last_checkpoint_turn);
    let interval = turns_since >= u32::from(cfg.interval_turns);
    let risk = risk_description(ctx);

    let frozen = all_pass
        && node.is_some_and(|n| edit_applied(ctx, n))
        && !task_complete_called_last_turn(ctx)
        && ctx.turns_on_node_with_tests_passing >= 2;

    // Cooldown: suppress unless Trigger 2 (first all-tests-pass).
    let cooldown_active = turns_since < u32::from(cfg.min_interval_turns) && !is_first_pass;
    if !cooldown_active {
        if is_first_pass {
            let name = node.map_or_else(String::new, |n| node_name(n).to_string());
            return CheckResult::Checkpoint {
                description: format!("All covering tests pass for {name} — solution frozen"),
                trigger: CheckpointTrigger::AllTestsPass {
                    node_name: name,
                    pass_count,
                },
                frozen_solution_detected: frozen,
            };
        }
        if spike {
            return CheckResult::Checkpoint {
                description: format!(
                    "PEVG spike ({prev_prev_pevg:.2}→{prev_pevg:.2}) — high-quality turn preserved"
                ),
                trigger: CheckpointTrigger::PevgSpike {
                    from: prev_prev_pevg,
                    to: prev_pevg,
                },
                frozen_solution_detected: frozen,
            };
        }
        if let Some(risk) = risk {
            return CheckResult::Checkpoint {
                description: format!("Pre-risky-action checkpoint — {risk}"),
                trigger: CheckpointTrigger::PreRiskyAction {
                    risk_description: risk,
                },
                frozen_solution_detected: frozen,
            };
        }
        if interval {
            return CheckResult::Checkpoint {
                description: format!("Interval checkpoint (turn {})", ctx.turn_number),
                trigger: CheckpointTrigger::IntervalReached {
                    turns_since_last: u8::try_from(turns_since).unwrap_or(u8::MAX),
                },
                frozen_solution_detected: frozen,
            };
        }
    }

    if frozen {
        let name = node.map_or_else(String::new, |n| node_name(n).to_string());
        return CheckResult::Warn {
            message: format!(
                "Frozen solution detected on {name} — all tests pass but task_complete not called"
            ),
            action_taken: SIMAction::InjectedCorrectionHint(FROZEN_SOLUTION_HINT.to_string()),
        };
    }
    CheckResult::Pass
}
