//! The prospective pre-flight gate (Phase 4.7): runs inside
//! `edit_file`/`create_file` execution between the in-memory
//! shadow construction and the disk write. `evaluate` records
//! Blocked outcomes immediately in the shared recorder (drained
//! by the loop into persisted failure counters for the
//! retrospective Layer-5 check); `record_applied` is called by
//! the tool only after the write actually lands.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};

use agent_core::config::PhasesConfig;
use agent_core::trace::sha256_hex;
use knowledge::parser::{ParserKind, ParserRegistry};

use super::preflight::{
    PendingEdit, PendingKind, PreflightConfig, PreflightFinding, PreflightOutcomeKind,
    PreflightRecord, PreflightVerdict,
};
use super::preflight_gates::{error_site_count, parse_tree, syntax_gate, type_gate};
use super::preflight_lint::{lint_gate, LintOutcome};
use crate::toolcall::tools::edit::apply_edit_shadow;

/// 0-based inclusive line range covered by `range` in `text`
/// (range clamped to the text bounds).
fn line_range_of_range(text: &str, range: std::ops::Range<usize>) -> (usize, usize) {
    let start = range.start.min(text.len());
    let end = range.end.min(text.len()).max(start);
    let start_line = text[..start].matches('\n').count();
    let inserted = &text[start..end];
    let mut end_line = start_line + inserted.matches('\n').count();
    if !inserted.is_empty() && inserted.ends_with('\n') {
        end_line = end_line.saturating_sub(1);
    }
    (start_line, end_line)
}

/// The prospective gate shared between the edit tools (writers)
/// and the loop (drainer).
pub struct PreflightGate {
    cfg: PreflightConfig,
    registry: ParserRegistry,
    recorder: Mutex<Vec<PreflightRecord>>,
    lint_cache: Mutex<HashMap<(String, String), LintOutcome>>,
}

impl PreflightGate {
    pub fn new(cfg: PreflightConfig) -> Self {
        Self {
            cfg,
            registry: ParserRegistry::new(),
            recorder: Mutex::new(Vec::new()),
            lint_cache: Mutex::new(HashMap::new()),
        }
    }

    pub fn disabled() -> Arc<Self> {
        Arc::new(Self::new(PreflightConfig::disabled()))
    }

    pub fn from_phases(phases: &PhasesConfig) -> Arc<Self> {
        Arc::new(Self::new(PreflightConfig::from_phases(phases)))
    }

    pub fn enabled(&self) -> bool {
        self.cfg.enabled
    }

    pub fn config(&self) -> &PreflightConfig {
        &self.cfg
    }

    /// Number of cached lint outcomes (tests/diagnostics).
    pub fn lint_cache_len(&self) -> usize {
        self.lock_cache().len()
    }

    fn lock_records(&self) -> MutexGuard<'_, Vec<PreflightRecord>> {
        match self.recorder.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        }
    }

    fn lock_cache(&self) -> MutexGuard<'_, HashMap<(String, String), LintOutcome>> {
        match self.lint_cache.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        }
    }

    /// Record a blocked outcome (pre-gate rejections included).
    pub fn record_blocked(&self, path: &str, error_type: &str, detail: &str) {
        self.lock_records().push(PreflightRecord {
            path: path.to_string(),
            outcome: PreflightOutcomeKind::Blocked,
            error_type: error_type.to_string(),
            detail: detail.to_string(),
        });
    }

    /// Record a landed write (called by the tool post-write).
    pub fn record_applied(&self, path: &str, warned: bool) {
        self.lock_records().push(PreflightRecord {
            path: path.to_string(),
            outcome: if warned {
                PreflightOutcomeKind::WarnApplied
            } else {
                PreflightOutcomeKind::Applied
            },
            error_type: String::new(),
            detail: String::new(),
        });
    }

    /// Take all records accumulated since the last drain.
    pub fn drain_records(&self) -> Vec<PreflightRecord> {
        std::mem::take(&mut *self.lock_records())
    }

    fn block(
        &self,
        pending: &PendingEdit,
        gate: &'static str,
        code: &str,
        message: String,
        line: Option<u32>,
    ) -> PreflightVerdict {
        let kind = match gate {
            "syntax" => "syntax",
            "lint" => "lint",
            "content_not_found" => "content_not_found",
            "already_exists" => "already_exists",
            _ => "type",
        };
        self.record_blocked(&pending.path, kind, &message);
        PreflightVerdict::Block {
            findings: vec![PreflightFinding {
                gate,
                code: code.to_string(),
                message,
                line,
                blocking: true,
            }],
        }
    }

    /// Run all gates over the pending write's shadow buffer.
    /// Blocked verdicts are recorded immediately; Pass/Warn are
    /// recorded by the caller after the write lands.
    pub fn evaluate(&self, pending: &PendingEdit) -> PreflightVerdict {
        if !self.cfg.enabled {
            return PreflightVerdict::Pass;
        }
        // 1. Shadow buffer construction.
        let (shadow, changed) = match pending.kind {
            PendingKind::Edit => {
                let (Some(current), Some(old), Some(new)) = (
                    pending.current.as_deref(),
                    pending.old_text.as_deref(),
                    pending.new_text.as_deref(),
                ) else {
                    return self.block(
                        pending,
                        "content_not_found",
                        "",
                        "edit is missing current/old/new text".to_string(),
                        None,
                    );
                };
                let Some(shadow) = apply_edit_shadow(current, old, new) else {
                    return self.block(
                        pending,
                        "content_not_found",
                        "",
                        format!(
                            "old_text not found in '{}' (tried exact and fuzzy matching)",
                            pending.path
                        ),
                        None,
                    );
                };
                let changed = line_range_of_range(&shadow.content, shadow.replace_range);
                (shadow.content, changed)
            }
            PendingKind::Create => {
                if pending.exists {
                    return self.block(
                        pending,
                        "already_exists",
                        "",
                        format!("File '{}' already exists", pending.path),
                        None,
                    );
                }
                let Some(content) = pending.content.as_deref() else {
                    return self.block(
                        pending,
                        "content_not_found",
                        "",
                        "create_file is missing content".to_string(),
                        None,
                    );
                };
                let last = content.lines().count().saturating_sub(1);
                (content.to_string(), (0, last))
            }
        };

        let mut findings: Vec<PreflightFinding> = Vec::new();

        // 2. Syntax + type gates over one shared parse tree.
        // Already-broken-file guard: when the current content
        // already has error sites and the shadow does not add
        // more, syntax blocks are suppressed (lint Errors are
        // downgraded below) — otherwise files that don't parse
        // could never be edited at all.
        let parsed = parse_tree(&self.registry, &pending.path, &shadow);
        let pre_broken_guard = match (&parsed, pending.current.as_deref()) {
            (Some((_, tree)), Some(current)) => {
                let shadow_sites = error_site_count(tree, &shadow);
                let current_sites = parse_tree(&self.registry, &pending.path, current)
                    .map_or(0, |(_, t)| error_site_count(&t, current));
                current_sites > 0 && shadow_sites <= current_sites
            }
            _ => false,
        };
        if let Some((kind, tree)) = &parsed {
            if !pre_broken_guard {
                if let Some(failure) = syntax_gate(tree, &shadow, changed) {
                    findings.push(PreflightFinding {
                        gate: "syntax",
                        code: String::new(),
                        message: failure.description,
                        line: Some(failure.line),
                        blocking: true,
                    });
                }
            }
            if *kind == ParserKind::Rust {
                for issue in type_gate(tree, &shadow, changed) {
                    findings.push(PreflightFinding {
                        gate: "type",
                        code: "type_mismatch".to_string(),
                        message: issue.description,
                        line: Some(issue.line),
                        blocking: true,
                    });
                }
            }
        }

        // 3. Lint gate (cached by path + shadow hash).
        let cache_key = (pending.path.clone(), sha256_hex(shadow.as_bytes()));
        let lint = {
            let mut cache = self.lock_cache();
            if let Some(cached) = cache.get(&cache_key) {
                cached.clone()
            } else {
                let outcome = lint_gate(&self.cfg, &pending.path, &shadow);
                cache.insert(cache_key, outcome.clone());
                outcome
            }
        };
        match lint {
            LintOutcome::Errors(errors) => {
                // Under the already-broken guard the file did not
                // parse before this edit either; surface lint
                // errors as warnings instead of blocking.
                for error in errors.iter().take(3) {
                    findings.push(PreflightFinding {
                        gate: "lint",
                        code: error.code.clone(),
                        message: error.message.clone(),
                        line: Some(error.line),
                        blocking: !pre_broken_guard,
                    });
                }
            }
            LintOutcome::Warnings(warnings) => {
                for warning in &warnings {
                    findings.push(PreflightFinding {
                        gate: "lint",
                        code: warning.code.clone(),
                        message: warning.message.clone(),
                        line: Some(warning.line),
                        blocking: false,
                    });
                }
            }
            LintOutcome::Timeout => {
                log::debug!("pre-flight lint timed out for {}", pending.path);
            }
            LintOutcome::Clean | LintOutcome::Skipped(_) => {}
        }

        // 4. Aggregate.
        if findings.iter().any(|f| f.blocking) {
            let first = findings.iter().find(|f| f.blocking).map_or("", |f| f.gate);
            let kind = match first {
                "lint" => "lint",
                "type" => "type",
                _ => "syntax",
            };
            let detail = findings
                .iter()
                .filter(|f| f.blocking)
                .take(2)
                .map(|f| f.message.as_str())
                .collect::<Vec<_>>()
                .join("; ");
            self.record_blocked(&pending.path, kind, &detail);
            return PreflightVerdict::Block { findings };
        }
        if findings.is_empty() {
            PreflightVerdict::Pass
        } else {
            PreflightVerdict::Warn { findings }
        }
    }
}
