//! SIM Layer 2 — FLAE (Failure Layer Attribution Engine) (4.2):
//! computes the turn's PEVG estimate and, when the latest turn
//! failed, classifies the failure into LAYER_1..4 so downstream
//! checks and the loop can pick the right intervention.
//!
//! Priority order (guide): LAYER_4 (environment) first — if the
//! environment is broken nothing else matters — then LAYER_3
//! (context loss), then LAYER_1 (specification, after a stuck
//! streak), with LAYER_2 (capability) as the default.

use super::pevg::{PevgConfig, PevgEstimate};
use super::signals::{estimate, latest_turn, parse_test_counts};
use super::types::{
    CheckOutcome, CheckResult, FailureLayer, SIMAction, SIMCheck, SIMContext, TraceRecent,
};

/// Environment-error substrings (case-insensitive) for LAYER_4.
/// The codebase has no regex dependency; literal scans suffice.
const ENV_PATTERNS: [&str; 8] = [
    "command not found",
    "permission denied",
    "no such file or directory",
    "environment variable",
    "enoent",
    "eacces",
    "connection refused",
    "network unreachable",
];

/// Qualified-name roots that are never evidence of context loss.
const BENIGN_QUALIFIED_ROOTS: [&str; 6] = ["std", "core", "alloc", "self", "super", "crate"];

/// History-size proxy for compaction risk (chars ≈ 3× tokens):
/// ≥120k chars ≈ 40k tokens of conversation history.
const CONTEXT_RISK_HISTORY_CHARS: usize = 120_000;

#[derive(Default)]
pub struct AttributionCheck {
    cfg: PevgConfig,
}

impl AttributionCheck {
    pub fn new(cfg: PevgConfig) -> Self {
        Self { cfg }
    }
}

impl SIMCheck for AttributionCheck {
    fn check(&self, ctx: &SIMContext<'_>) -> CheckResult {
        self.evaluate(ctx).result
    }

    fn check_full(&self, ctx: &SIMContext<'_>) -> CheckOutcome {
        self.evaluate(ctx)
    }

    fn layer_number(&self) -> u8 {
        2
    }

    fn name(&self) -> &str {
        "FLAE"
    }
}

impl AttributionCheck {
    fn evaluate(&self, ctx: &SIMContext<'_>) -> CheckOutcome {
        let pevg = estimate(ctx, &self.cfg);
        match classify(ctx, &pevg) {
            None => CheckOutcome {
                result: CheckResult::Pass,
                pevg: Some(pevg),
                attribution: None,
            },
            Some((layer, detail)) => CheckOutcome {
                result: layer_verdict(layer, detail.as_deref()),
                pevg: Some(pevg),
                attribution: Some(layer),
            },
        }
    }
}

fn run_tests_failed(output: Option<&str>) -> bool {
    output
        .and_then(parse_test_counts)
        .is_some_and(|c| c.fail > 0)
}

/// Classify the latest turn's failure, if any. Returns the layer
/// plus an optional human-readable detail for the verdict message.
fn classify(ctx: &SIMContext<'_>, pevg: &PevgEstimate) -> Option<(FailureLayer, Option<String>)> {
    let latest = latest_turn(ctx.action_trace_recent)?;
    let rows: Vec<&TraceRecent> = ctx
        .action_trace_recent
        .iter()
        .filter(|r| r.turn == latest)
        .collect();
    let any_tool_results = rows.iter().any(|r| r.action_type == "TOOL_RESULT");
    let has_failure = rows.iter().any(|r| {
        (r.action_type == "TOOL_RESULT" && r.success == Some(false))
            || (r.tool_name.as_deref() == Some("run_tests")
                && run_tests_failed(r.output.as_deref()))
    });
    if !has_failure && (pevg.forward_this_turn || !any_tool_results) {
        return None;
    }
    if has_env_pattern(&rows) {
        return Some((FailureLayer::Layer4, None));
    }
    if let Some(detail) = context_failure_detail(ctx) {
        return Some((FailureLayer::Layer3, Some(detail)));
    }
    if is_spec_failure(ctx) {
        return Some((FailureLayer::Layer1, None));
    }
    Some((FailureLayer::Layer2, None))
}

fn has_env_pattern(rows: &[&TraceRecent]) -> bool {
    rows.iter().any(|r| {
        r.tool_name.as_deref() == Some("run_command")
            && r.output.as_deref().is_some_and(|out| {
                let haystack = out.to_lowercase();
                ENV_PATTERNS.iter().any(|p| haystack.contains(p))
            })
    })
}

fn normalize_path(path: &str) -> String {
    path.trim().trim_start_matches("./").replace('\\', "/")
}

fn current_node_file(ctx: &SIMContext<'_>) -> Option<String> {
    let node_id = ctx
        .task_plan
        .topological_order
        .get(ctx.current_node_index)?;
    ctx.task_plan
        .nodes
        .iter()
        .find(|n| n.node_id == *node_id)
        .map(|n| normalize_path(&n.file_path.display().to_string()))
}

fn context_failure_detail(ctx: &SIMContext<'_>) -> Option<String> {
    // Wrong-file edit: the most recent edit targeted another file.
    if let Some((_, input, _)) = ctx
        .last_tool_calls
        .iter()
        .rev()
        .find(|(name, _, _)| name == "edit_file" || name == "create_file")
    {
        let edited = input
            .get("path")
            .and_then(serde_json::Value::as_str)
            .map(normalize_path);
        if let (Some(edited), Some(current)) = (edited, current_node_file(ctx)) {
            if edited != current {
                return Some(format!(
                    "edit target does not match current node (edited {edited}, current node file is {current})"
                ));
            }
        }
    }
    // Off-scope qualified names in the model's last text response.
    if let Some(response) = ctx.last_model_response {
        if let Some(name) = offscope_qualified_name(ctx, response) {
            return Some(format!(
                "response references {name}, which is outside the current node's scope"
            ));
        }
    }
    // Compaction-risk history size.
    let history_chars: usize = ctx
        .conversation_history
        .iter()
        .map(|m| m.content.len())
        .sum();
    if history_chars >= CONTEXT_RISK_HISTORY_CHARS {
        return Some(format!(
            "conversation history is very large ({history_chars} chars); earlier context may have been compacted away"
        ));
    }
    None
}

fn offscope_qualified_name(ctx: &SIMContext<'_>, response: &str) -> Option<String> {
    let mut allowed: Vec<String> = Vec::new();
    for node in &ctx.task_plan.nodes {
        allowed.push(normalize_path(&node.qualified_name));
    }
    for token in response.split(|c: char| !c.is_alphanumeric() && c != '_' && c != ':') {
        if !token.contains("::") {
            continue;
        }
        let root = token.split("::").next().unwrap_or("");
        if BENIGN_QUALIFIED_ROOTS.contains(&root) {
            continue;
        }
        let entity = token.rsplit("::").next().unwrap_or(token);
        let in_scope = allowed.iter().any(|q| {
            q == token
                || q.ends_with(&format!("::{entity}"))
                || q.rsplit("::").next() == Some(entity)
        });
        if !in_scope {
            return Some(token.to_string());
        }
    }
    None
}

fn is_spec_failure(ctx: &SIMContext<'_>) -> bool {
    if ctx.consecutive_no_progress_turns < 3 {
        return false;
    }
    // run_tests failing in at least 3 distinct turns of the window.
    let mut failing_turns: Vec<u32> = Vec::new();
    let mut successful_edit = false;
    for row in ctx.action_trace_recent {
        if row.action_type != "TOOL_RESULT" {
            continue;
        }
        match row.tool_name.as_deref() {
            Some("run_tests") => {
                if (run_tests_failed(row.output.as_deref()) || row.success == Some(false))
                    && !failing_turns.contains(&row.turn)
                {
                    failing_turns.push(row.turn);
                }
            }
            Some("edit_file") | Some("create_file") => {
                if row.success == Some(true) {
                    successful_edit = true;
                }
            }
            _ => {}
        }
    }
    failing_turns.len() >= 3 && !successful_edit
}

fn layer_verdict(layer: FailureLayer, detail: Option<&str>) -> CheckResult {
    match layer {
        FailureLayer::Layer4 => CheckResult::Warn {
            message: "LAYER_4 execution failure detected — environment/tool infrastructure, not model output"
                .to_string(),
            action_taken: SIMAction::InjectedCorrectionHint(
                "The last failure came from the environment or tool infrastructure, not from your code. Do not change code to fix it; note the environment error in your response and continue with what does work."
                    .to_string(),
            ),
        },
        FailureLayer::Layer3 => CheckResult::Warn {
            message: format!(
                "LAYER_3 context failure{}",
                detail.map_or_else(String::new, |d| format!(" — {d}"))
            ),
            action_taken: SIMAction::None,
        },
        FailureLayer::Layer1 => CheckResult::Block {
            reason: "LAYER_1 specification failure — escalating to developer".to_string(),
            instruction: Some(
                "The agent has made no measurable progress for 3+ turns with the same failing tests, which suggests the task specification may be ambiguous or misunderstood. Stop here and escalate: ask the developer to clarify the exact expected behavior, signatures, and test expectations before continuing."
                    .to_string(),
            ),
        },
        FailureLayer::Layer2 => CheckResult::Pass,
    }
}
