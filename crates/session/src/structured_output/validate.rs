//! Post-hoc validation layer (sub-phase 2.5, checks 2–5): schema
//! conformance via the `jsonschema` crate, referential integrity,
//! topological-order validity, and semantic coherence. Runs even when
//! Ollama enforced the schema natively. Auto-correctable inconsistencies
//! (budget↔complexity, `multi_agent_viable`) are fixed deterministically
//! on a cloned value and recorded; everything else fails `passed` and
//! feeds the correction protocol. Check 1 (JSON parsability) lives in
//! the transport (`call.rs`).

use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::structured_output::schema::full_schema;

/// Valid `change_type` values (mirrors `agent_core::types::ChangeType`;
/// asserted against the derived schema in tests).
pub const VALID_CHANGE_TYPES: [&str; 9] = [
    "Fix",
    "Feature",
    "Refactor",
    "Test",
    "Migration",
    "Config",
    "Dependency",
    "Documentation",
    "Chore",
];

/// One schema-conformance failure, shaped for the correction prompt.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SchemaError {
    /// JSON Pointer into the instance, e.g. `/nodes/0/change_type`.
    pub path: String,
    pub message: String,
    /// The offending value found at `path`, rendered.
    pub actual: Option<String>,
    /// What the schema required (kind description from the validator).
    pub required: Option<String>,
}

/// A deterministic fix applied by the semantic checks.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AutoCorrection {
    pub field: String,
    pub from: String,
    pub to: String,
}

/// Outcome of post-hoc validation. `passed` requires no schema,
/// referential, or semantic *errors*; warnings never block.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ValidationReport {
    pub passed: bool,
    pub schema_errors: Vec<SchemaError>,
    pub referential_errors: Vec<String>,
    /// Blocking semantic failures (e.g. too-short descriptions) —
    /// these trigger the correction protocol.
    pub semantic_errors: Vec<String>,
    /// Non-blocking observations (qualified-name hook).
    pub semantic_warnings: Vec<String>,
    pub auto_corrections_applied: Vec<AutoCorrection>,
}

impl ValidationReport {
    /// Total blocking errors (drives correction + regression checks).
    pub fn blocking_error_count(&self) -> u32 {
        let total =
            self.schema_errors.len() + self.referential_errors.len() + self.semantic_errors.len();
        u32::try_from(total).unwrap_or(u32::MAX)
    }

    /// Short human summary for trace payloads and logs.
    pub fn summary(&self) -> String {
        format!(
            "schema_errors={} referential_errors={} semantic_errors={} warnings={} auto_corrections={}",
            self.schema_errors.len(),
            self.referential_errors.len(),
            self.semantic_errors.len(),
            self.semantic_warnings.len(),
            self.auto_corrections_applied.len()
        )
    }
}

/// Seam for qualified-name verification against the knowledge graph.
/// The definitive check is DFPEP (Phase 3); here it only ever warns.
pub trait QualifiedNameChecker: Send + Sync {
    fn check(&self, qualified_names: &[String]) -> Vec<String>;
}

/// Default checker: no graph access yet, never warns.
pub struct NoopQualifiedNameChecker;

impl QualifiedNameChecker for NoopQualifiedNameChecker {
    fn check(&self, _qualified_names: &[String]) -> Vec<String> {
        Vec::new()
    }
}

/// Expected `token_budget` per complexity level (guide-fixed mapping).
pub fn expected_budget(complexity: &str) -> Option<u32> {
    match complexity {
        "Simple" => Some(15_000),
        "Moderate" => Some(35_000),
        "Complex" => Some(75_000),
        _ => None,
    }
}

fn cached_validator() -> Option<&'static jsonschema::Validator> {
    static VALIDATOR: OnceLock<Result<jsonschema::Validator, String>> = OnceLock::new();
    VALIDATOR
        .get_or_init(|| jsonschema::validator_for(full_schema()).map_err(|err| err.to_string()))
        .as_ref()
        .ok()
}

fn value_at_path<'a>(root: &'a Value, path: &str) -> Option<&'a Value> {
    let mut current = root;
    for segment in path.split('/').skip(1) {
        let segment = segment.replace("~1", "/").replace("~0", "~");
        current = match current {
            Value::Object(map) => map.get(&segment)?,
            Value::Array(items) => items.get(segment.parse::<usize>().ok()?)?,
            _ => return None,
        };
    }
    Some(current)
}

fn render_compact(value: &Value) -> String {
    let text = value.to_string();
    if text.chars().count() > 80 {
        format!("{}…", text.chars().take(80).collect::<String>())
    } else {
        text
    }
}

pub(crate) fn as_u32(value: Option<&Value>) -> Option<u32> {
    value
        .and_then(Value::as_u64)
        .and_then(|n| u32::try_from(n).ok())
}

/// Validate a parsed plan value. Returns the report and the (possibly
/// auto-corrected) value that should be deserialized / stored.
pub fn validate_plan(
    value: &Value,
    name_checker: &dyn QualifiedNameChecker,
) -> (ValidationReport, Value) {
    let mut corrected = value.clone();
    let mut report = ValidationReport {
        passed: false,
        schema_errors: Vec::new(),
        referential_errors: Vec::new(),
        semantic_errors: Vec::new(),
        semantic_warnings: Vec::new(),
        auto_corrections_applied: Vec::new(),
    };

    // Check 2 — schema conformance (jsonschema crate, draft from meta).
    match cached_validator() {
        Some(validator) => {
            for error in validator.iter_errors(value).take(10) {
                let path = error.instance_path().to_string();
                report.schema_errors.push(SchemaError {
                    actual: value_at_path(value, &path).map(render_compact),
                    required: Some(format!("{:?}", error.kind())),
                    message: error.to_string(),
                    path,
                });
            }
        }
        None => report
            .semantic_warnings
            .push("schema validator unavailable; conformance skipped".to_string()),
    }

    check_referential(&corrected, &mut report);
    check_topological(&corrected, &mut report);
    check_semantic(&mut corrected, name_checker, &mut report);

    report.passed = report.blocking_error_count() == 0;
    (report, corrected)
}

fn node_ids(value: &Value) -> Vec<u32> {
    value
        .get("nodes")
        .and_then(Value::as_array)
        .map(|nodes| {
            nodes
                .iter()
                .filter_map(|node| as_u32(node.get("node_id")))
                .collect()
        })
        .unwrap_or_default()
}

/// Check 3 — referential integrity.
fn check_referential(value: &Value, report: &mut ValidationReport) {
    let ids = node_ids(value);
    if ids.is_empty() {
        return; // schema layer already reports structural problems
    }
    let id_set: HashSet<u32> = ids.iter().copied().collect();
    if id_set.len() != ids.len() {
        report
            .referential_errors
            .push("duplicate node_id values in nodes array".to_string());
    }

    if let Some(edges) = value.get("edges").and_then(Value::as_array) {
        for (index, edge) in edges.iter().enumerate() {
            let from = as_u32(edge.get("from_node"));
            let to = as_u32(edge.get("to_node"));
            match (from, to) {
                (Some(from), Some(to)) => {
                    if from == to {
                        report
                            .referential_errors
                            .push(format!("edges[{index}] references itself (node {from})"));
                    }
                    if !id_set.contains(&from) {
                        report.referential_errors.push(format!(
                            "edges[{index}].from_node {from} is not a valid node_id"
                        ));
                    }
                    if !id_set.contains(&to) {
                        report.referential_errors.push(format!(
                            "edges[{index}].to_node {to} is not a valid node_id"
                        ));
                    }
                }
                _ => report
                    .referential_errors
                    .push(format!("edges[{index}] missing integer endpoints")),
            }
        }
    }

    // Topological completeness: same set, each exactly once.
    if let Some(topo) = value.get("topological_order").and_then(Value::as_array) {
        let topo_ids: Vec<u32> = topo
            .iter()
            .filter_map(Value::as_u64)
            .filter_map(|n| u32::try_from(n).ok())
            .collect();
        let topo_set: HashSet<u32> = topo_ids.iter().copied().collect();
        if topo_set != id_set || topo_ids.len() != ids.len() {
            report
                .referential_errors
                .push("topological_order must contain every node_id exactly once".to_string());
        }
    }

    // Parallel groups: cover every id exactly once, and no DependsOn
    // edge may sit inside a single group.
    let mut group_of: HashMap<u32, usize> = HashMap::new();
    if let Some(groups) = value.get("parallel_groups").and_then(Value::as_array) {
        for (group_index, group) in groups.iter().enumerate() {
            if let Some(members) = group.as_array() {
                for member in members {
                    if let Some(id) = as_u32(Some(member)) {
                        if let Some(prev) = group_of.insert(id, group_index) {
                            report.referential_errors.push(format!(
                                "node {id} appears in parallel_groups[{prev}] and parallel_groups[{group_index}]"
                            ));
                        }
                    }
                }
            }
        }
        if group_of.len() != id_set.len() || !id_set.iter().all(|id| group_of.contains_key(id)) {
            report
                .referential_errors
                .push("parallel_groups must cover every node_id exactly once".to_string());
        }
        if let Some(edges) = value.get("edges").and_then(Value::as_array) {
            for edge in edges {
                if edge.get("edge_type").and_then(Value::as_str) == Some("DependsOn") {
                    let from = as_u32(edge.get("from_node"));
                    let to = as_u32(edge.get("to_node"));
                    if let (Some(from), Some(to)) = (from, to) {
                        if let (Some(gf), Some(gt)) = (group_of.get(&from), group_of.get(&to)) {
                            if gf == gt {
                                report.referential_errors.push(format!(
                                    "DependsOn edge {from} -> {to} lies inside parallel group {gf}"
                                ));
                            }
                        }
                    }
                }
            }
        }
    }
}

/// Check 4 — topological order respects every DependsOn edge
/// (`from_node` depends on `to_node`, so `to_node` must come first).
fn check_topological(value: &Value, report: &mut ValidationReport) {
    let Some(topo) = value.get("topological_order").and_then(Value::as_array) else {
        return;
    };
    let mut position: HashMap<u32, usize> = HashMap::new();
    for (index, entry) in topo.iter().enumerate() {
        if let Some(id) = as_u32(Some(entry)) {
            position.insert(id, index);
        }
    }
    let Some(edges) = value.get("edges").and_then(Value::as_array) else {
        return;
    };
    for (index, edge) in edges.iter().enumerate() {
        if edge.get("edge_type").and_then(Value::as_str) != Some("DependsOn") {
            continue;
        }
        let (Some(from), Some(to)) = (as_u32(edge.get("from_node")), as_u32(edge.get("to_node")))
        else {
            continue;
        };
        if let (Some(pos_from), Some(pos_to)) = (position.get(&from), position.get(&to)) {
            if pos_to > pos_from {
                report.referential_errors.push(format!(
                    "edges[{index}] DependsOn violation: node {to} must appear before node {from} in topological_order"
                ));
            }
        }
    }
}

/// Check 5 — semantic coherence, with deterministic auto-corrections.
fn check_semantic(
    value: &mut Value,
    name_checker: &dyn QualifiedNameChecker,
    report: &mut ValidationReport,
) {
    // Budget ↔ complexity.
    let complexity = value
        .get("complexity")
        .and_then(Value::as_str)
        .map(str::to_string);
    if let (Some(_), Some(expected)) = (
        complexity.as_deref(),
        complexity.as_deref().and_then(expected_budget),
    ) {
        if let Some(actual) = as_u32(value.get("token_budget")) {
            if actual != expected {
                value["token_budget"] = json!(expected);
                report.auto_corrections_applied.push(AutoCorrection {
                    field: "token_budget".to_string(),
                    from: actual.to_string(),
                    to: expected.to_string(),
                });
            }
        }
    }

    // multi_agent_viable requires >= 2 non-empty parallel groups.
    if value.get("multi_agent_viable").and_then(Value::as_bool) == Some(true) {
        let non_empty_groups = value
            .get("parallel_groups")
            .and_then(Value::as_array)
            .map(|groups| {
                groups
                    .iter()
                    .filter(|g| g.as_array().is_some_and(|a| !a.is_empty()))
                    .count()
            })
            .unwrap_or(0);
        if non_empty_groups < 2 {
            value["multi_agent_viable"] = json!(false);
            report.auto_corrections_applied.push(AutoCorrection {
                field: "multi_agent_viable".to_string(),
                from: "true".to_string(),
                to: "false".to_string(),
            });
        }
    }

    // Non-empty, meaningful change descriptions (blocking).
    let mut qualified_names: Vec<String> = Vec::new();
    if let Some(nodes) = value.get("nodes").and_then(Value::as_array) {
        for (index, node) in nodes.iter().enumerate() {
            let description = node
                .get("change_description")
                .and_then(Value::as_str)
                .unwrap_or("");
            if description.chars().count() < 10 {
                report.semantic_errors.push(format!(
                    "nodes[{index}].change_description is too short ({} chars): {description:?}",
                    description.chars().count()
                ));
            }
            if let Some(name) = node.get("qualified_name").and_then(Value::as_str) {
                qualified_names.push(name.to_string());
            }
        }
    }
    report
        .semantic_warnings
        .extend(name_checker.check(&qualified_names));
}

// Partial recovery lives in `partial.rs`; re-exported here so callers
// keep a single validate import surface.
pub use super::partial::{partial_recovery, PartialPlan};
