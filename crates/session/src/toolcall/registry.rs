//! Tool registry (sub-phase 2.4; TRL Stage 0 formalized in 3.3):
//! name → executor mapping populated at session start, plus the
//! Stage 0 gate every call passes through first — alias resolution
//! (camelCase model mistakes redirect to canonical snake_case) and
//! the phase-scope check against the schemas.rs catalog.
//! Real implementations replaced the 2.4 stubs in sub-phase 3.3
//! without touching the dispatcher contract.

use std::collections::hash_map::Entry;
use std::collections::HashMap;
use std::sync::Arc;

use agent_core::types::Phase;
use tools::{StubTool, Tool};

use super::schemas::{authorized_tools, ALL_TOOL_NAMES};

/// camelCase aliases models commonly emit for the canonical
/// snake_case catalog names.
pub const ALIASES: [(&str, &str); 16] = [
    ("searchCode", "search_code"),
    ("getEntity", "get_entity"),
    ("getFile", "get_file"),
    ("getCallers", "get_callers"),
    ("getDependencies", "get_dependencies"),
    ("getSchema", "get_schema"),
    ("listFiles", "list_files"),
    ("runCommand", "run_command"),
    ("editFile", "edit_file"),
    ("createFile", "create_file"),
    ("runTests", "run_tests"),
    ("gitStatus", "git_status"),
    ("gitDiff", "git_diff"),
    ("gitCommit", "git_commit"),
    ("installPackage", "install_package"),
    ("taskComplete", "task_complete"),
];

/// Outcome of Stage 0: registry resolution + phase-scope check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stage0Result {
    /// Name resolved (exactly or via alias) and authorized here.
    Authorized { canonical: String },
    /// No canonical name or alias matched (model-hallucinated name).
    ToolNotFound {
        name: String,
        did_you_mean: Option<String>,
    },
    /// Tool exists but is not authorized in the current phase.
    PhaseViolation {
        tool_name: String,
        current_phase: Phase,
        authorized_phases: Vec<Phase>,
    },
}

/// The session's tool executors, keyed by canonical name.
pub struct ToolRegistry {
    tools: HashMap<String, Arc<dyn Tool>>,
}

impl ToolRegistry {
    pub fn new() -> Self {
        Self {
            tools: HashMap::new(),
        }
    }

    /// Register a tool under its canonical name. Duplicate
    /// registration is a programming error and panics at startup.
    // Startup-only invariant (guide T1): a duplicate here means a
    // wiring bug, not a runtime condition — fail fast beats
    // silently shadowing a tool.
    #[allow(clippy::panic)]
    pub fn register(&mut self, tool: Arc<dyn Tool>) {
        let name = tool.name().to_string();
        match self.tools.entry(name.clone()) {
            Entry::Vacant(entry) => {
                entry.insert(tool);
            }
            Entry::Occupied(_) => panic!("Duplicate tool name: {name}"),
        }
    }

    pub fn get(&self, name: &str) -> Option<Arc<dyn Tool>> {
        self.tools.get(name).cloned()
    }

    pub fn names(&self) -> Vec<String> {
        let mut names: Vec<String> = self.tools.keys().cloned().collect();
        names.sort();
        names
    }

    pub fn len(&self) -> usize {
        self.tools.len()
    }

    pub fn is_empty(&self) -> bool {
        self.tools.is_empty()
    }

    /// Canonical name for a model-supplied name: exact hit, else
    /// alias redirect (only when the canonical tool is registered).
    pub fn resolve(&self, name: &str) -> Option<String> {
        if self.tools.contains_key(name) {
            return Some(name.to_string());
        }
        let canonical = ALIASES
            .iter()
            .find(|(alias, _)| *alias == name)
            .map(|(_, canonical)| *canonical)?;
        self.tools
            .contains_key(canonical)
            .then(|| canonical.to_string())
    }

    /// TRL Stage 0: resolve the name, then check phase scope
    /// against the schemas.rs catalog (single authorization source).
    pub fn stage0_check(&self, name: &str, phase: Phase) -> Stage0Result {
        match self.resolve(name) {
            Some(canonical) => {
                if authorized_tools(phase).contains(&canonical.as_str()) {
                    Stage0Result::Authorized { canonical }
                } else {
                    Stage0Result::PhaseViolation {
                        authorized_phases: phases_authorizing(&canonical),
                        tool_name: canonical,
                        current_phase: phase,
                    }
                }
            }
            None => Stage0Result::ToolNotFound {
                name: name.to_string(),
                did_you_mean: self.did_you_mean(name),
            },
        }
    }

    /// Closest registered name by Jaro-Winkler similarity, when it
    /// clears the confidence threshold (guide `did_you_mean`).
    fn did_you_mean(&self, name: &str) -> Option<String> {
        let mut best: Option<(f64, &String)> = None;
        for candidate in self.tools.keys() {
            let score = strsim::jaro_winkler(name, candidate);
            if best.is_none_or(|(best_score, _)| score > best_score) {
                best = Some((score, candidate));
            }
        }
        match best {
            Some((score, candidate)) if score >= 0.8 => Some(candidate.clone()),
            _ => None,
        }
    }
}

/// Phases whose catalog scope includes `tool` (inverse lookup).
fn phases_authorizing(tool: &str) -> Vec<Phase> {
    [Phase::Orient, Phase::Plan, Phase::Execute, Phase::Verify]
        .into_iter()
        .filter(|phase| authorized_tools(*phase).contains(&tool))
        .collect()
}

impl Default for ToolRegistry {
    fn default() -> Self {
        Self::new()
    }
}

/// Registry with all 16 catalog tools as stubs (2.4 scope decision;
/// tests and degraded fallback only — run.rs uses the real registry).
pub fn stub_registry() -> ToolRegistry {
    let mut registry = ToolRegistry::new();
    for name in ALL_TOOL_NAMES {
        registry.register(Arc::new(StubTool::new(name)));
    }
    registry
}
