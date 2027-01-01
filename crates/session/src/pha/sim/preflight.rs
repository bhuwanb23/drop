//! SIM Layer 5 — Pre-Flight (Phase 4.7): the first *prospective*
//! check. The gate (`preflight_gate`) runs inside
//! `edit_file`/`create_file` execution (between the in-memory
//! shadow construction and the disk write) and blocks broken
//! edits before they land: syntax (Tree-sitter, changed lines),
//! Rust type-consistency heuristics, and a fast lint gate
//! (`rustfmt` for `.rs`, templates otherwise). The retrospective
//! Layer-5 check (`preflight_check`) is fed by the gate's shared
//! recorder, drained by the loop into persisted per-file failure
//! counters; it warns when the same file keeps being blocked
//! with the same error type. This module holds the shared
//! config and verdict/record types.

use agent_core::config::PhasesConfig;
use serde_json::{json, Value};

/// One caller-supplied lint command for a set of extensions
/// (argv tokens; `{file}` is replaced with the temp file path).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LintTemplate {
    pub extensions: Vec<String>,
    pub argv: Vec<String>,
}

/// Pre-flight configuration (from `[phases] preflight_*`).
#[derive(Debug, Clone)]
pub struct PreflightConfig {
    pub enabled: bool,
    pub lint_timeout_ms: u32,
    pub lint_templates: Vec<LintTemplate>,
}

impl Default for PreflightConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            lint_timeout_ms: 2000,
            lint_templates: Vec::new(),
        }
    }
}

impl PreflightConfig {
    pub fn from_phases(phases: &PhasesConfig) -> Self {
        Self {
            enabled: phases.preflight_enabled,
            lint_timeout_ms: phases.preflight_lint_timeout_ms,
            lint_templates: Vec::new(),
        }
    }

    pub fn disabled() -> Self {
        Self {
            enabled: false,
            ..Self::default()
        }
    }
}

/// Whether the pending write is an edit or a create.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PendingKind {
    Edit,
    Create,
}

/// One pending tool write handed to the gate. `current` is the
/// on-disk content for edits; `exists` matters for creates.
#[derive(Debug, Clone)]
pub struct PendingEdit {
    pub path: String,
    pub kind: PendingKind,
    pub current: Option<String>,
    pub old_text: Option<String>,
    pub new_text: Option<String>,
    pub content: Option<String>,
    pub exists: bool,
}

impl PendingEdit {
    pub fn edit(path: &str, current: &str, old_text: &str, new_text: &str) -> Self {
        Self {
            path: path.to_string(),
            kind: PendingKind::Edit,
            current: Some(current.to_string()),
            old_text: Some(old_text.to_string()),
            new_text: Some(new_text.to_string()),
            content: None,
            exists: true,
        }
    }

    pub fn create(path: &str, content: &str, exists: bool) -> Self {
        Self {
            path: path.to_string(),
            kind: PendingKind::Create,
            current: None,
            old_text: None,
            new_text: None,
            content: Some(content.to_string()),
            exists,
        }
    }
}

/// One gate finding (blocking or warning-level).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreflightFinding {
    /// "syntax" | "lint" | "type"
    pub gate: &'static str,
    pub code: String,
    pub message: String,
    pub line: Option<u32>,
    pub blocking: bool,
}

/// Gate verdict for one pending write.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PreflightVerdict {
    Pass,
    Warn { findings: Vec<PreflightFinding> },
    Block { findings: Vec<PreflightFinding> },
}

impl PreflightVerdict {
    pub fn is_block(&self) -> bool {
        matches!(self, Self::Block { .. })
    }

    /// Short counter kind of the first blocking finding
    /// ("syntax" / "lint" / "type" / "content_not_found" /
    /// "already_exists") for retrospective counting.
    pub fn block_kind(&self) -> Option<&'static str> {
        match self {
            Self::Block { findings } => findings.first().map(|f| match f.gate {
                "lint" => "lint",
                "type" => "type",
                "content_not_found" => "content_not_found",
                "already_exists" => "already_exists",
                _ => "syntax",
            }),
            _ => None,
        }
    }

    /// Model-facing error_type for a Block verdict.
    pub fn block_error_type(&self) -> &'static str {
        match self.block_kind() {
            Some("lint") => "pre_flight_lint",
            Some("type") => "pre_flight_type",
            Some("content_not_found") => "pre_flight_content_not_found",
            Some("already_exists") => "already_exists",
            _ => "pre_flight_syntax",
        }
    }

    pub fn block_detail(&self) -> String {
        match self {
            Self::Block { findings } => findings
                .iter()
                .take(2)
                .map(|f| f.message.as_str())
                .collect::<Vec<_>>()
                .join("; "),
            _ => String::new(),
        }
    }

    pub fn block_suggestion(&self) -> &'static str {
        match self.block_kind() {
            Some("lint") => "Fix the lint errors listed above before applying the edit.",
            Some("type") => {
                "Make the last expression match the declared return type (or change \
                 the declared type deliberately)."
            }
            Some("content_not_found") => {
                "The file may have changed since you last read it. Call get_file to \
                 read the current content, then retry with the actual current text."
            }
            Some("already_exists") => "Use edit_file to modify it, or get_file to read it.",
            _ => {
                "Check that all braces, parentheses, and brackets are properly closed \
                 after your edit; re-read the affected region with get_file."
            }
        }
    }

    /// JSON array of warning findings for the success payload.
    pub fn warnings_json(&self) -> Value {
        match self {
            Self::Warn { findings } => json!(findings
                .iter()
                .map(|f| json!({
                    "line": f.line,
                    "code": if f.code.is_empty() { f.gate } else { f.code.as_str() },
                    "message": f.message,
                }))
                .collect::<Vec<_>>()),
            _ => json!([]),
        }
    }
}

/// Outcome classification recorded for the retrospective layer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreflightOutcomeKind {
    Applied,
    WarnApplied,
    Blocked,
}

/// One recorded gate/tool outcome (drained by the loop).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreflightRecord {
    pub path: String,
    pub outcome: PreflightOutcomeKind,
    pub error_type: String,
    pub detail: String,
}
