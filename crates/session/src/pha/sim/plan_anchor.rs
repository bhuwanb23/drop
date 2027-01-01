//! SIM Layer 3 — Plan Anchor Check (4.5): detects plan drift in the
//! previous turn (wrong entity, scope expansion, covering-test
//! confusion, completed-node revisit, response divergence) and
//! re-injects a compact current-node anchor. Consumes Layer 2's
//! same-run `LAYER_3` attribution (4.4 rebind) as corroborating
//! evidence. Pure evaluator: the loop persists the drift counter,
//! applies history trims, and records trace events (4.3/4.4 pattern).

use agent_core::config::PhasesConfig;
use agent_core::types::{NodeId, Phase, TDGNode};
use serde_json::Value;
use std::collections::HashSet;

use super::anchor_text::{build_anchor, node_label, section1_only, DriftClass, DriftSeverity};
use super::pevg::PevgState;
use super::signals::latest_turn;
use super::types::{CheckResult, FailureLayer, SIMAction, SIMCheck, SIMContext, SkipReason};

/// Drift-escalation thresholds from `[phases]` (guide defaults).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlanAnchorConfig {
    /// Consecutive drift turns before the loop trims history;
    /// 0 disables the trim rung.
    pub trim_after_turns: u8,
    /// Consecutive drift turns (at HIGH+ severity) before Block;
    /// 0 disables the Block rung.
    pub block_after_turns: u8,
    /// Messages removed by one trim.
    pub trim_messages: u16,
}

impl Default for PlanAnchorConfig {
    fn default() -> Self {
        Self {
            trim_after_turns: 3,
            block_after_turns: 5,
            trim_messages: 10,
        }
    }
}

impl PlanAnchorConfig {
    pub fn from_phases(phases: &PhasesConfig) -> Self {
        Self {
            trim_after_turns: phases.anchor_trim_after_turns,
            block_after_turns: phases.anchor_block_after_turns,
            trim_messages: phases.anchor_trim_messages,
        }
    }

    pub fn trim_enabled(&self) -> bool {
        self.trim_after_turns > 0 && self.trim_messages > 0
    }

    pub fn block_enabled(&self) -> bool {
        self.block_after_turns > 0
    }
}

/// One parsed tool call from the previous turn.
#[derive(Debug, Default)]
struct CallInfo {
    path: Option<String>,
    entity: Option<String>,
    include_body: bool,
    targets: Vec<String>,
}

fn norm_path(p: &str) -> String {
    let p = p.replace('\\', "/");
    p.strip_prefix("./").unwrap_or(&p).to_string()
}

fn arg_str<'a>(v: &'a Value, keys: &[&str]) -> Option<&'a str> {
    keys.iter()
        .find_map(|k| v.get(*k).and_then(Value::as_str))
        .filter(|s| !s.is_empty())
}

fn parse_call(name: &str, input: &Value) -> CallInfo {
    let mut info = CallInfo::default();
    match name {
        "edit_file" | "create_file" => {
            info.path = arg_str(input, &["path", "file_path"]).map(norm_path);
        }
        "get_entity" => {
            info.entity = arg_str(input, &["name", "entity", "qualified_name"]).map(str::to_string);
            info.include_body = input
                .get("include_body")
                .and_then(Value::as_bool)
                .unwrap_or(false);
        }
        "run_tests" => {
            if let Some(arr) = input.get("targets").and_then(Value::as_array) {
                info.targets = arr
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect();
            }
        }
        _ => {}
    }
    info
}

/// Previous-turn tool calls: from `action_trace_recent` at the latest
/// turn; falls back to `last_tool_calls` when the trace slice carries
/// no tool rows (e.g. harness-seeded contexts).
fn previous_turn_calls(ctx: &SIMContext<'_>) -> Vec<(String, CallInfo)> {
    let mut out = Vec::new();
    if let Some(turn) = latest_turn(ctx.action_trace_recent) {
        for row in ctx.action_trace_recent.iter().filter(|r| r.turn == turn) {
            let Some(name) = &row.tool_name else { continue };
            let input = row
                .tool_input
                .as_deref()
                .and_then(|s| serde_json::from_str::<Value>(s).ok())
                .unwrap_or(Value::Null);
            out.push((name.clone(), parse_call(name, &input)));
        }
    }
    if out.is_empty() {
        for (name, input, _) in ctx.last_tool_calls {
            out.push((name.clone(), parse_call(name, input)));
        }
    }
    out
}

fn current_node<'a>(ctx: &SIMContext<'a>) -> Option<&'a TDGNode> {
    let node_id = ctx
        .task_plan
        .topological_order
        .get(ctx.current_node_index)?;
    ctx.task_plan.nodes.iter().find(|n| n.node_id == *node_id)
}

fn node_by_id<'a>(ctx: &SIMContext<'a>, id: &NodeId) -> Option<&'a TDGNode> {
    ctx.task_plan.nodes.iter().find(|n| &n.node_id == id)
}

/// Entity match: exact qualified/entity name, or a `::`-suffix match
/// (the model often reads by short name).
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

fn file_matches(node: &TDGNode, given_norm: &str) -> bool {
    norm_path(&node.file_path.display().to_string()) == given_norm
}

/// Layer 3: plan anchor (drift detection + anchor injection decision).
#[derive(Debug, Clone, Copy)]
pub struct PlanAnchorCheck {
    cfg: PlanAnchorConfig,
}

impl PlanAnchorCheck {
    pub fn new(cfg: PlanAnchorConfig) -> Self {
        Self { cfg }
    }

    pub fn config(&self) -> PlanAnchorConfig {
        self.cfg
    }
}

impl SIMCheck for PlanAnchorCheck {
    fn check(&self, ctx: &SIMContext<'_>) -> CheckResult {
        let Some(current) = current_node(ctx) else {
            return CheckResult::Skipped {
                reason: SkipReason::NotApplicable,
            };
        };
        let plan = ctx.task_plan;
        let layer3 = ctx.last_attribution == Some(FailureLayer::Layer3);
        let layer2 = ctx.last_attribution == Some(FailureLayer::Layer2);
        let pevg_state = ctx.last_pevg_result.as_ref().map(|p| p.state);
        let stalled = pevg_state == Some(PevgState::Stalled);

        let calls = previous_turn_calls(ctx);
        let current_id = current.node_id;
        // Legitimate targets: current node + edge neighbors.
        let mut neighbor_ids: HashSet<NodeId> = HashSet::new();
        for e in &plan.edges {
            if e.from_node == current_id {
                neighbor_ids.insert(e.to_node);
            } else if e.to_node == current_id {
                neighbor_ids.insert(e.from_node);
            }
        }
        let is_completed = |n: &TDGNode| ctx.completed_node_ids.contains(&n.node_id);
        let is_legit_file = |p: &str| {
            file_matches(current, p)
                || neighbor_ids
                    .iter()
                    .filter_map(|id| node_by_id(ctx, id))
                    .any(|n| file_matches(n, p))
        };
        let is_legit_entity = |name: &str| {
            entity_matches(current, name)
                || neighbor_ids
                    .iter()
                    .filter_map(|id| node_by_id(ctx, id))
                    .any(|n| entity_matches(n, name))
        };
        let completed_file = |p: &str| {
            plan.nodes
                .iter()
                .filter(|n| is_completed(n))
                .any(|n| file_matches(n, p))
        };
        let completed_entity = |name: &str| {
            plan.nodes
                .iter()
                .filter(|n| is_completed(n))
                .any(|n| entity_matches(n, name))
        };
        let in_any_plan_file = |p: &str| plan.nodes.iter().any(|n| file_matches(n, p));

        let mut classes: Vec<DriftClass> = Vec::new();
        let mut wrong_file: Option<String> = None;
        let mut wrong_tests: Vec<String> = Vec::new();
        let mut wrong_completed: Option<NodeId> = None;
        let mut class1_target_entity: Option<String> = None;
        let mut task_complete_seen = false;

        for (name, info) in &calls {
            match name.as_str() {
                "task_complete" => task_complete_seen = true,
                "edit_file" | "create_file" => {
                    let Some(p) = &info.path else { continue };
                    if completed_file(p) {
                        if !classes.contains(&DriftClass::CompletedRevisit) {
                            classes.push(DriftClass::CompletedRevisit);
                        }
                        if wrong_completed.is_none() {
                            wrong_completed = plan
                                .nodes
                                .iter()
                                .find(|n| is_completed(n) && file_matches(n, p))
                                .map(|n| n.node_id);
                        }
                    } else if !in_any_plan_file(p) {
                        if !classes.contains(&DriftClass::ScopeExpansion) {
                            classes.push(DriftClass::ScopeExpansion);
                        }
                        if wrong_file.is_none() {
                            wrong_file = Some(p.clone());
                        }
                    } else if !is_legit_file(p) {
                        if !classes.contains(&DriftClass::WrongEntity) {
                            classes.push(DriftClass::WrongEntity);
                        }
                        if wrong_file.is_none() {
                            wrong_file = Some(p.clone());
                        }
                    }
                }
                "get_entity" => {
                    let Some(ent) = &info.entity else { continue };
                    if info.include_body && completed_entity(ent) {
                        if !classes.contains(&DriftClass::CompletedRevisit) {
                            classes.push(DriftClass::CompletedRevisit);
                        }
                        if wrong_completed.is_none() {
                            wrong_completed = plan
                                .nodes
                                .iter()
                                .find(|n| is_completed(n) && entity_matches(n, ent))
                                .map(|n| n.node_id);
                        }
                    } else if !is_legit_entity(ent) && !completed_entity(ent) {
                        if !classes.contains(&DriftClass::WrongEntity) {
                            classes.push(DriftClass::WrongEntity);
                        }
                        if class1_target_entity.is_none() {
                            class1_target_entity = Some(ent.clone());
                        }
                    }
                }
                "run_tests" => {
                    if !info.targets.is_empty()
                        && !current.covering_tests.is_empty()
                        && !info
                            .targets
                            .iter()
                            .any(|t| current.covering_tests.contains(t))
                    {
                        if !classes.contains(&DriftClass::TestConfusion) {
                            classes.push(DriftClass::TestConfusion);
                        }
                        if wrong_tests.is_empty() {
                            wrong_tests = info.targets.clone();
                        }
                    }
                }
                _ => {}
            }
        }

        // Class 5: response divergence (text only, PEVG degraded/stalled).
        if let Some(resp) = ctx.last_model_response {
            let degraded = matches!(pevg_state, Some(PevgState::Degraded | PevgState::Stalled));
            if degraded && !resp.trim().is_empty() {
                let lower = resp.to_lowercase();
                let basename = current
                    .file_path
                    .file_name()
                    .map(|s| s.to_string_lossy().to_lowercase())
                    .unwrap_or_default();
                let mentions = (!node_label(current).is_empty()
                    && lower.contains(&node_label(current).to_lowercase()))
                    || (!current.entity_name.is_empty()
                        && lower.contains(&current.entity_name.to_lowercase()))
                    || (!basename.is_empty() && lower.contains(&basename));
                if !mentions && !classes.contains(&DriftClass::ResponseDivergence) {
                    classes.push(DriftClass::ResponseDivergence);
                }
            }
        }

        let drift_fired = !classes.is_empty() || layer3;
        if !drift_fired {
            return CheckResult::Pass;
        }
        let effective = ctx.drift_consecutive_turns.saturating_add(1);

        // Severity per class + corroboration upgrades (guide table).
        let mut severity = DriftSeverity::Low;
        for class in &classes {
            let mut sev = class.base_severity();
            if layer3 {
                sev = sev.bumped();
            }
            if stalled
                && matches!(
                    class,
                    DriftClass::WrongEntity
                        | DriftClass::TestConfusion
                        | DriftClass::ResponseDivergence
                )
            {
                sev = sev.bumped();
            }
            severity = severity.max(sev);
        }
        if layer3 {
            // Attribution alone (no class) still anchors at MEDIUM.
            severity = severity.max(DriftSeverity::Medium);
        }

        // False-positive suppressor: downgrade aggregate to LOW.
        let mut fp = task_complete_seen || layer2;
        if !fp {
            // C1 natural advance: current tests all passed last turn
            // and a Class-1 target belongs to the next node.
            let all_passed = ctx
                .last_test_results
                .get(&current_id)
                .is_some_and(|r| r.fail_count == 0 && r.pass_count > 0);
            if all_passed {
                let next_id = plan
                    .topological_order
                    .iter()
                    .skip(ctx.current_node_index + 1)
                    .find(|id| !ctx.completed_node_ids.contains(id));
                if let Some(next) = next_id.and_then(|id| node_by_id(ctx, id)) {
                    let hits_next = wrong_file.as_deref().is_some_and(|p| file_matches(next, p))
                        || class1_target_entity
                            .as_deref()
                            .is_some_and(|e| entity_matches(next, e));
                    if hits_next {
                        fp = true;
                    }
                }
            }
        }
        if !fp {
            // C2: Class-1 target entity named in the change description.
            if let Some(ent) = &class1_target_entity {
                let desc = current.change_description.to_lowercase();
                if desc.contains(&ent.to_lowercase()) {
                    fp = true;
                }
            }
        }
        if fp {
            severity = DriftSeverity::Low;
        }

        let label = classes
            .iter()
            .min_by_key(|c| match c {
                DriftClass::ScopeExpansion => 0,
                DriftClass::WrongEntity => 1,
                DriftClass::CompletedRevisit => 2,
                DriftClass::TestConfusion => 3,
                DriftClass::ResponseDivergence => 4,
            })
            .map(|c| c.label().to_string())
            .unwrap_or_else(|| "LAYER_3 attribution".to_string());

        // Escalation: persistent HIGH+ drift becomes a forced reset.
        if self.cfg.block_enabled()
            && effective >= self.cfg.block_after_turns
            && severity >= DriftSeverity::High
        {
            let tests = if current.covering_tests.is_empty() {
                "none listed".to_string()
            } else {
                current.covering_tests.join(", ")
            };
            let targets_debug = format!("{:?}", current.covering_tests);
            let instruction = format!(
                "The agent has been working in the wrong area for {effective} consecutive \
                 turns. Resetting context.\n\n\
                 Your current task:\n  Node {pos}/{total}: {kind} — {name}\n  File: {file}\n  \
                 Change: {desc}\n\nCovering tests: {tests}\n\n\
                 Start by calling: get_entity(\"{name}\", include_body=true)\n\
                 Then: edit the entity according to the change description.\n\
                 Then: run_tests(targets={targets})",
                pos = ctx.current_node_index + 1,
                total = plan.topological_order.len().max(plan.nodes.len()),
                kind = current.change_type,
                name = node_label(current),
                file = norm_path(&current.file_path.display().to_string()),
                desc = current.change_description,
                targets = targets_debug,
            );
            return CheckResult::Block {
                reason: format!(
                    "plan drift persisted for {effective} consecutive turns ({label}, severity {})",
                    severity.label()
                ),
                instruction: Some(instruction),
            };
        }

        // LOW without LAYER_3 corroboration: soft Section-1 hint only.
        if severity == DriftSeverity::Low && !layer3 {
            let text = section1_only(plan, current, ctx.current_node_index);
            return CheckResult::Warn {
                message: format!(
                    "plan drift detected — soft reminder injected ({label}, severity LOW, \
                     {effective} consecutive turn(s))"
                ),
                action_taken: SIMAction::InjectedCorrectionHint(text),
            };
        }

        let evidence = DriftEvidence {
            wrong_file: &wrong_file,
            wrong_tests: &wrong_tests,
            wrong_completed,
        };
        let directive = build_directive(ctx, current, &classes, severity, &evidence);
        let anchor = build_anchor(
            plan,
            current,
            ctx.current_node_index,
            ctx.completed_node_ids,
            &classes,
            directive.as_deref(),
        );
        CheckResult::Warn {
            message: format!(
                "plan drift detected — anchor injected ({label}, severity {}, {effective} \
                 consecutive turn(s))",
                severity.label()
            ),
            action_taken: SIMAction::InjectedPlanAnchor(anchor),
        }
    }

    fn layer_number(&self) -> u8 {
        3
    }

    fn name(&self) -> &str {
        "PlanAnchor"
    }

    fn is_applicable(&self, ctx: &SIMContext<'_>) -> bool {
        ctx.current_phase == Phase::Execute && !ctx.task_plan.nodes.is_empty()
    }
}

/// Evidence gathered during the detection pass, handed to the
/// directive builder.
struct DriftEvidence<'a> {
    wrong_file: &'a Option<String>,
    wrong_tests: &'a [String],
    wrong_completed: Option<NodeId>,
}

/// Class-specific one-line correction (guide Section 4), chosen by
/// detection priority. Present at HIGH+ severity, for Class 3 at
/// any severity (its intervention *is* the tests reminder), and
/// for Class 4 at MEDIUM+ (guide Test 5's progress reminder).
fn build_directive(
    ctx: &SIMContext<'_>,
    current: &TDGNode,
    classes: &[DriftClass],
    severity: DriftSeverity,
    evidence: &DriftEvidence<'_>,
) -> Option<String> {
    let wrong_file = evidence.wrong_file;
    let wrong_tests = evidence.wrong_tests;
    let wrong_completed = evidence.wrong_completed;
    let has = |c: DriftClass| classes.contains(&c);
    let high = severity >= DriftSeverity::High;
    if has(DriftClass::ScopeExpansion) && high {
        return wrong_file
            .as_ref()
            .map(|f| format!("Do not edit {f} — it is not in the plan."));
    }
    if has(DriftClass::WrongEntity) && high {
        return Some(format!(
            "Return to editing {} in {}.",
            node_label(current),
            norm_path(&current.file_path.display().to_string())
        ));
    }
    if has(DriftClass::CompletedRevisit) && severity >= DriftSeverity::Medium {
        let done = wrong_completed
            .and_then(|id| ctx.task_plan.nodes.iter().find(|n| n.node_id == id))
            .map(|n| {
                let pos = ctx
                    .task_plan
                    .topological_order
                    .iter()
                    .position(|x| *x == n.node_id)
                    .map_or(0, |p| p + 1);
                format!("Node {pos} ({}) is complete", node_label(n))
            })
            .unwrap_or_else(|| "A completed node".to_string());
        return Some(format!(
            "{done} — work only on node {}.",
            ctx.current_node_index + 1
        ));
    }
    if has(DriftClass::TestConfusion) {
        return Some(format!(
            "Run only the covering tests listed above, not {}.",
            wrong_tests.join(", ")
        ));
    }
    if has(DriftClass::ResponseDivergence) && high {
        return Some(format!(
            "Focus on the current node. {}",
            current.change_description
        ));
    }
    None
}
