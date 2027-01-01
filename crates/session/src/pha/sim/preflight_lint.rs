//! Pre-flight Gate 2 (Phase 4.7): fast lint via `rustfmt`
//! (temp file, `.rs` only in v1) or caller-supplied command
//! templates for other extensions. Parse errors are Errors
//! (blocking); formatting diffs are Warnings. Results are
//! cached by the gate under `(path, sha256(shadow))`.

use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use super::preflight::{LintTemplate, PreflightConfig};
use crate::toolcall::tools::process::run_process;

/// One lint finding (error or warning level).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LintFinding {
    pub line: u32,
    pub code: String,
    pub message: String,
}

/// Gate-2 outcome (cacheable).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum LintOutcome {
    Clean,
    Warnings(Vec<LintFinding>),
    Errors(Vec<LintFinding>),
    Timeout,
    Skipped(String),
}

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Temp file for lint execution; deleted on drop (guide lifecycle).
struct TempFileGuard {
    path: std::path::PathBuf,
}

impl TempFileGuard {
    fn write(ext: &str, content: &str) -> std::io::Result<Self> {
        let n = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let name = format!(
            "agent_preflight_{}_{n}.{}",
            std::process::id(),
            if ext.is_empty() { "txt" } else { ext }
        );
        let path = std::env::temp_dir().join(name);
        std::fs::write(&path, content)?;
        Ok(Self { path })
    }
}

impl Drop for TempFileGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

/// Line number from a rustfmt diff header, if `line` is one.
fn diff_header_line(line: &str) -> Option<u32> {
    let rest = line.strip_prefix("Diff in ")?;
    if let Some(idx) = rest.find(" at line ") {
        let digits: String = rest[idx + 9..]
            .chars()
            .take_while(|c| c.is_ascii_digit())
            .collect();
        return digits.parse().ok();
    }
    let rest = rest.strip_suffix(':')?;
    let (_, num) = rest.rsplit_once(':')?;
    num.parse().ok()
}

fn first_matching_template<'a>(
    templates: &'a [LintTemplate],
    ext: &str,
) -> Option<&'a LintTemplate> {
    templates
        .iter()
        .find(|t| t.extensions.iter().any(|e| e.eq_ignore_ascii_case(ext)))
}

/// Gate 2: `.rs` → `rustfmt --edition 2021 --check` on a temp file
/// (parse errors = Errors, formatting diffs = Warnings); other
/// extensions run a configured template or skip.
pub(crate) fn lint_gate(cfg: &PreflightConfig, path: &str, shadow: &str) -> LintOutcome {
    let ext = Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_string();
    let timeout = Duration::from_millis(u64::from(cfg.lint_timeout_ms.max(1)));
    let Ok(temp) = TempFileGuard::write(&ext, shadow) else {
        return LintOutcome::Skipped("temp file write failed".to_string());
    };
    let temp_path = temp.path.to_string_lossy().into_owned();
    let cwd = temp.path.parent().map_or_else(
        || std::path::Path::new(".").to_path_buf(),
        Path::to_path_buf,
    );
    if ext.eq_ignore_ascii_case("rs") {
        let argv = vec![
            "rustfmt".to_string(),
            "--edition".to_string(),
            "2021".to_string(),
            "--check".to_string(),
            temp_path,
        ];
        let capture = run_process(&argv, &cwd, timeout);
        if capture.timed_out {
            return LintOutcome::Timeout;
        }
        if capture.exit_code.is_none() {
            return LintOutcome::Skipped(format!("rustfmt unavailable: {}", capture.stderr.trim()));
        }
        let parse_error = capture
            .stderr
            .lines()
            .find(|l| {
                l.trim_start().starts_with("error")
                    || l.contains("Failed to parse")
                    || l.contains("unexpected closing")
            })
            .map(str::to_string);
        if let Some(message) = parse_error {
            return LintOutcome::Errors(vec![LintFinding {
                line: 1,
                code: "rustfmt_parse".to_string(),
                message,
            }]);
        }
        if capture.exit_code == Some(0) {
            return LintOutcome::Clean;
        }
        // Formatting diffs only: one warning per
        // `Diff in <path>:<line>:` header (legacy rustfmt wrote
        // `Diff in <path> at line <line>:` — accept both).
        let mut warnings = Vec::new();
        for line in capture.stdout.lines() {
            let lineno = diff_header_line(line);
            if let Some(line_no) = lineno {
                warnings.push(LintFinding {
                    line: line_no,
                    code: "rustfmt".to_string(),
                    message: "formatting differs from rustfmt".to_string(),
                });
                if warnings.len() >= 10 {
                    break;
                }
            }
        }
        if warnings.is_empty() {
            return LintOutcome::Clean;
        }
        return LintOutcome::Warnings(warnings);
    }
    let Some(template) = first_matching_template(&cfg.lint_templates, &ext) else {
        return LintOutcome::Skipped(format!("no linter configured for .{ext}"));
    };
    let argv: Vec<String> = template
        .argv
        .iter()
        .map(|a| a.replace("{file}", &temp_path))
        .collect();
    let capture = run_process(&argv, &cwd, timeout);
    if capture.timed_out {
        return LintOutcome::Timeout;
    }
    if capture.exit_code.is_none() {
        return LintOutcome::Skipped(format!("lint spawn failed: {}", capture.stderr.trim()));
    }
    if capture.exit_code == Some(0) {
        LintOutcome::Clean
    } else {
        let message = capture
            .stderr
            .lines()
            .find(|l| !l.trim().is_empty())
            .unwrap_or("lint failed")
            .trim()
            .chars()
            .take(200)
            .collect();
        LintOutcome::Errors(vec![LintFinding {
            line: 1,
            code: "lint".to_string(),
            message,
        }])
    }
}
