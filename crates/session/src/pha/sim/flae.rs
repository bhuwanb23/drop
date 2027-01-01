//! SIM Layer 2 — FLAE (Failure Layer Attribution Engine) (4.2):
//! computes the turn's PEVG estimate and, when the latest turn
//! failed, classifies the failure into LAYER_1..4 so downstream
//! checks and the loop can pick the right intervention.
//! 4.4 adds the model retry rule: a LAYER_2 (capability) failure
//! escalates the model tier when the retry budget allows
//! ([`super::retry`]); other layers never escalate.
//!
//! Priority order (guide): LAYER_4 (environment) first — if the
//! environment is broken nothing else matters — then LAYER_3
//! (context loss), then LAYER_1 (specification, after a stuck
//! streak), with LAYER_2 (capability) as the default.

use agent_core::types::TDGNode;

use super::flae_detail::{env_failure_detail, layer4_hint};
use super::pevg::{PevgConfig, PevgEstimate};
use super::retry::{self, RetryPolicy};
use super::signals::{estimate, latest_turn, parse_test_counts};
use super::types::{
    CheckOutcome, CheckResult, FailureLayer, SIMAction, SIMCheck, SIMContext, TraceRecent,
};

/// Qualified-name roots that are never evidence of context loss.
const BENIGN_QUALIFIED_ROOTS: [&str; 6] = ["std", "core", "alloc", "self", "super", "crate"];

/// History-size proxy for compaction risk (chars ≈ 3× tokens):
/// ≥120k chars ≈ 40k tokens of conversation history.
const CONTEXT_RISK_HISTORY_CHARS: usize = 120_000;

#[derive(Default)]
pub struct AttributionCheck {
    cfg: PevgConfig,
    retry_policy: RetryPolicy,
}

impl AttributionCheck {
    pub fn new(cfg: PevgConfig, retry_policy: RetryPolicy) -> Self {
        Self { cfg, retry_policy }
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
                loop_signal: None,
            },
            Some((layer, detail)) => CheckOutcome {
                result: self.layer_verdict(ctx, layer, detail.as_deref()),
                pevg: Some(pevg),
                attribution: Some(layer),
                loop_signal: None,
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
    // Real `run_tests` trace rows carry no parseable counts in
    // `tool_output` (the tool itself succeeds; failures are data),
    // so the detector-attributed per-node result is the reliable
    // fail signal (4.4; TECCS reads the same map).
    let node_test_failed = current_node(ctx)
        .and_then(|n| ctx.last_test_results.get(&n.node_id))
        .is_some_and(|r| r.fail_count > 0);
    let has_failure = node_test_failed
        || rows.iter().any(|r| {
            (r.action_type == "TOOL_RESULT" && r.success == Some(false))
                || (r.tool_name.as_deref() == Some("run_tests")
                    && run_tests_failed(r.output.as_deref()))
        });
    if !has_failure && (pevg.forward_this_turn || !any_tool_results) {
        return None;
    }
    if let Some(specific) = env_failure_detail(&rows) {
        return Some((FailureLayer::Layer4, Some(specific)));
    }
    if let Some(detail) = context_failure_detail(ctx) {
        return Some((FailureLayer::Layer3, Some(detail)));
    }
    if is_spec_failure(ctx) {
        return Some((FailureLayer::Layer1, None));
    }
    Some((FailureLayer::Layer2, None))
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

fn current_node<'a>(ctx: &SIMContext<'a>) -> Option<&'a TDGNode> {
    let node_id = ctx
        .task_plan
        .topological_order
        .get(ctx.current_node_index)?;
    ctx.task_plan.nodes.iter().find(|n| n.node_id == *node_id)
}

/// LAYER_1 developer-escalation instruction (guide template;
/// fields without a ctx source — test file:line — are omitted).
fn layer1_instruction(ctx: &SIMContext<'_>) -> String {
    let total = ctx.task_plan.topological_order.len();
    let (entity, file, change, test_name) = match current_node(ctx) {
        Some(node) => {
            let test = ctx
                .last_test_results
                .get(&node.node_id)
                .and_then(|r| r.targets.first())
                .map_or_else(|| "unknown_target".to_string(), |t| t.clone());
            (
                node.qualified_name.clone(),
                normalize_path(&node.file_path.display().to_string()),
                node.change_description.clone(),
                test,
            )
        }
        None => (
            "unknown".to_string(),
            "unknown".to_string(),
            String::new(),
            "unknown_target".to_string(),
        ),
    };
    format!(
        "[AGENT] Task specification requires developer input.\n\
         \n\
         The agent has been unable to make progress on node {}/{total}:\n\
         \x20 Entity: {entity}\n\
         \x20 File:   {file}\n\
         \x20 Change: {change}\n\
         \n\
         Stuck for {} consecutive turns. The following test has been\n\
         failing consistently:\n\
         \x20 Test: {test_name}\n\
         \n\
         This failure does not appear to be a code error — the test may\n\
         be testing behavior that conflicts with the task description.\n\
         \n\
         Developer actions:\n\
         \x20 1. Review the failing test to understand its expected behavior\n\
         \x20 2. Clarify the task if the expected behavior is ambiguous\n\
         \x20 3. Resume: agent session resume {}\n\
         \x20\x20\x20\x20(or restart with a clearer task description)",
        ctx.current_node_index + 1,
        ctx.consecutive_no_progress_turns,
        ctx.session_id,
    )
}

impl AttributionCheck {
    fn layer_verdict(
        &self,
        ctx: &SIMContext<'_>,
        layer: FailureLayer,
        detail: Option<&str>,
    ) -> CheckResult {
        match layer {
            FailureLayer::Layer4 => CheckResult::Warn {
                message: format!(
                    "LAYER_4 execution failure: {}",
                    detail.unwrap_or("environment/tool infrastructure error")
                ),
                action_taken: SIMAction::InjectedCorrectionHint(layer4_hint(detail)),
            },
            FailureLayer::Layer3 => CheckResult::Warn {
                message: format!(
                    "LAYER_3 context failure: {}",
                    detail.unwrap_or("context loss suspected")
                ),
                action_taken: SIMAction::None,
            },
            FailureLayer::Layer1 => CheckResult::Block {
                reason: format!(
                    "LAYER_1 specification failure after {} stuck turns",
                    ctx.consecutive_no_progress_turns
                ),
                instruction: Some(layer1_instruction(ctx)),
            },
            FailureLayer::Layer2 => {
                // 4.4 retry rule: capability failures may escalate
                // the model tier when every budget allows.
                match retry::evaluate(
                    &self.retry_policy,
                    ctx.current_tier,
                    ctx.retry_count_this_node,
                    ctx.retry_count_this_session,
                    ctx.budget_tracker.current_state,
                ) {
                    Ok(to_tier) => CheckResult::Warn {
                        message: format!(
                            "LAYER_2 capability failure — escalating to Tier {to_tier} for the next model call"
                        ),
                        action_taken: SIMAction::EscalateModelTier {
                            from_tier: ctx.current_tier,
                            to_tier,
                        },
                    },
                    Err(reason) => CheckResult::Warn {
                        message: format!(
                            "LAYER_2 capability failure — escalation exhausted ({} retries used, {})",
                            ctx.retry_count_this_node,
                            reason.describe()
                        ),
                        action_taken: SIMAction::None,
                    },
                }
            }
        }
    }
}
