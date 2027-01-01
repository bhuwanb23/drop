//! FLAE LAYER_4 detail helpers (extracted from `flae.rs` in 4.4
//! to keep both files under the 400-line limit): environment /
//! RFEE stage-6 failure detection over the latest turn's rows,
//! and the per-class correction hints.

use super::types::TraceRecent;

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

/// LAYER_4 detection (4.4): returns a specific-error label for
/// the verdict message. RFEE stage-6 edit failures (the file
/// changed under the model) win first, then environment patterns
/// in `run_command`/`run_tests` outputs.
pub fn env_failure_detail(rows: &[&TraceRecent]) -> Option<String> {
    let stage6 = rows.iter().any(|r| {
        r.tool_name.as_deref() == Some("edit_file")
            && r.success == Some(false)
            && r.output
                .as_deref()
                .is_some_and(|out| out.to_lowercase().contains("old_text not found"))
    });
    if stage6 {
        return Some("RFEE stage 6 edit failure: old_text not found in file".to_string());
    }
    for r in rows {
        if !matches!(r.tool_name.as_deref(), Some("run_command" | "run_tests")) {
            continue;
        }
        let Some(out) = r.output.as_deref() else {
            continue;
        };
        let haystack = out.to_lowercase();
        if haystack.contains("environment variable") {
            return Some("missing environment variable".to_string());
        }
        if haystack.contains("command not found") {
            return Some("command not found".to_string());
        }
        if ENV_PATTERNS.iter().any(|p| haystack.contains(p)) {
            return Some("environment/tool infrastructure error".to_string());
        }
    }
    None
}

/// Correction hint injected for a LAYER_4 failure, specific to
/// the detected error class (guide 4.4).
pub fn layer4_hint(detail: Option<&str>) -> String {
    match detail {
        Some(d) if d.contains("old_text not found") => {
            "The file content you are trying to edit was not found. Call get_entity or get_file first to read the current content."
                .to_string()
        }
        Some(d) if d.contains("environment variable") => {
            "This is an environment error, not a code error. Do not edit application code. Report the missing configuration."
                .to_string()
        }
        Some(d) if d.contains("command not found") => {
            "The required tool is not installed in this environment. Report this to the developer."
                .to_string()
        }
        _ => "The last failure came from the environment or tool infrastructure, not from your code. Do not change code to fix it; note the environment error in your response and continue with what does work."
            .to_string(),
    }
}
