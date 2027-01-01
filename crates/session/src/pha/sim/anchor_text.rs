//! Plan-anchor text builder (4.5): constructs the compact,
//! current-node-focused re-statement of the ValidatedEditPlan that
//! Layer 3 injects when plan drift is detected. Pure functions over
//! plan/node snapshots; the 400-token ceiling is enforced by dropping
//! Section 2 lines, then Section 3 lines (Sections 1 and 4 are kept).

use agent_core::types::ids::NodeId;
use agent_core::types::planning::{TDGNode, TaskPlanFull};
use std::collections::HashSet;

/// Hard ceiling for a full anchor, in estimated tokens.
pub const MAX_ANCHOR_TOKENS: usize = 400;

/// Estimated token count (chars / 4 heuristic — no tokenizer here).
pub fn estimate_tokens(text: &str) -> usize {
    text.chars().count().div_ceil(4)
}

/// The five drift classes (guide order in comments is detection
/// priority, highest severity first).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DriftClass {
    ScopeExpansion,
    WrongEntity,
    CompletedRevisit,
    TestConfusion,
    ResponseDivergence,
}

impl DriftClass {
    pub fn label(self) -> &'static str {
        match self {
            DriftClass::ScopeExpansion => "scope expansion",
            DriftClass::WrongEntity => "wrong entity edited",
            DriftClass::CompletedRevisit => "completed node revisit",
            DriftClass::TestConfusion => "covering test confusion",
            DriftClass::ResponseDivergence => "response divergence",
        }
    }

    pub fn base_severity(self) -> DriftSeverity {
        match self {
            DriftClass::ScopeExpansion => DriftSeverity::Critical,
            DriftClass::WrongEntity => DriftSeverity::High,
            DriftClass::CompletedRevisit | DriftClass::TestConfusion => DriftSeverity::Medium,
            DriftClass::ResponseDivergence => DriftSeverity::Low,
        }
    }
}

/// Aggregated drift severity (Low < Medium < High < Critical).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DriftSeverity {
    Low,
    Medium,
    High,
    Critical,
}

impl DriftSeverity {
    pub fn label(self) -> &'static str {
        match self {
            DriftSeverity::Low => "LOW",
            DriftSeverity::Medium => "MEDIUM",
            DriftSeverity::High => "HIGH",
            DriftSeverity::Critical => "CRITICAL",
        }
    }

    /// One level up, capped at Critical.
    pub fn bumped(self) -> DriftSeverity {
        match self {
            DriftSeverity::Low => DriftSeverity::Medium,
            DriftSeverity::Medium => DriftSeverity::High,
            DriftSeverity::High | DriftSeverity::Critical => DriftSeverity::Critical,
        }
    }
}

/// Node display name: qualified name when known, else entity name.
pub fn node_label(node: &TDGNode) -> &str {
    if node.qualified_name.is_empty() {
        &node.entity_name
    } else {
        &node.qualified_name
    }
}

fn path_str(node: &TDGNode) -> String {
    node.file_path.display().to_string().replace('\\', "/")
}

fn section1(plan: &TaskPlanFull, current: &TDGNode, current_pos: usize) -> String {
    let tests = if current.covering_tests.is_empty() {
        "none listed".to_string()
    } else {
        current.covering_tests.join(", ")
    };
    format!(
        "CURRENT POSITION [plan anchor]:\n\
         Node {pos} of {total} — {kind}: {name}\n\
         File: {file}\n\
         Change: {desc}\n\
         Tests: {tests}",
        pos = current_pos + 1,
        total = plan.topological_order.len().max(plan.nodes.len()),
        kind = current.change_type,
        name = node_label(current),
        file = path_str(current),
        desc = current.change_description,
        tests = tests,
    )
}

fn completed_lines(plan: &TaskPlanFull, completed: &HashSet<NodeId>) -> Vec<String> {
    let mut lines = Vec::new();
    for id in &plan.topological_order {
        if completed.contains(id) {
            if let Some(node) = plan.nodes.iter().find(|n| n.node_id == *id) {
                lines.push(format!("  ✓ {}", node_label(node)));
            }
        }
    }
    lines
}

fn authorized_files(plan: &TaskPlanFull) -> Vec<String> {
    let mut files: Vec<String> = Vec::new();
    for node in &plan.nodes {
        let f = path_str(node);
        if !files.contains(&f) {
            files.push(f);
        }
    }
    files.sort();
    files
}

/// Assemble the anchor from its sections, truncating Section 2 then
/// Section 3 (line-wise from the end) until the estimate fits.
pub fn build_anchor(
    plan: &TaskPlanFull,
    current: &TDGNode,
    current_pos: usize,
    completed: &HashSet<NodeId>,
    classes: &[DriftClass],
    directive: Option<&str>,
) -> String {
    let s1 = section1(plan, current, current_pos);
    let mut s2: Option<Vec<String>> = if classes.contains(&DriftClass::CompletedRevisit) {
        let lines = completed_lines(plan, completed);
        (!lines.is_empty()).then_some(lines)
    } else {
        None
    };
    let mut s3: Option<Vec<String>> = if classes.contains(&DriftClass::ScopeExpansion) {
        let lines = authorized_files(plan);
        (!lines.is_empty()).then_some(lines)
    } else {
        None
    };
    let s4 = directive.map(str::to_string);

    let assemble = |s2: &Option<Vec<String>>, s3: &Option<Vec<String>>| -> String {
        let mut parts = vec![s1.clone()];
        if let Some(lines) = s2 {
            let mut sec = String::from("COMPLETED (do not modify):");
            for line in lines {
                sec.push('\n');
                sec.push_str(line);
            }
            parts.push(sec);
        }
        if let Some(lines) = s3 {
            let mut sec = String::from("AUTHORIZED FILES (only these may be edited):");
            for line in lines {
                sec.push_str(&format!("\n  {line}"));
            }
            parts.push(sec);
        }
        if let Some(d) = &s4 {
            parts.push(d.to_string());
        }
        parts.join("\n\n")
    };

    let mut out = assemble(&s2, &s3);
    while estimate_tokens(&out) > MAX_ANCHOR_TOKENS {
        if let Some(lines) = &mut s2 {
            if lines.len() > 1 {
                lines.pop();
                out = assemble(&s2, &s3);
                continue;
            }
            s2 = None;
            out = assemble(&s2, &s3);
            continue;
        }
        if let Some(lines) = &mut s3 {
            if lines.len() > 1 {
                lines.pop();
                out = assemble(&s2, &s3);
                continue;
            }
            s3 = None;
            out = assemble(&s2, &s3);
            continue;
        }
        break;
    }
    out
}

/// Section-1-only soft reminder (LOW severity / FP-suppressed turns).
pub fn section1_only(plan: &TaskPlanFull, current: &TDGNode, current_pos: usize) -> String {
    section1(plan, current, current_pos)
}
