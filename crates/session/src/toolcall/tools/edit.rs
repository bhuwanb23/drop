//! File-mutating tools (sub-phase 3.3): `edit_file` with a minimal
//! 3-stage fuzzy matcher (the guide's 6-stage RFEE was never built
//! in knowledge — substring search over normalized line windows
//! stands in), and `create_file`. Both resolve paths under the
//! project root and flush the ReadCache after writing (invalidation
//! freshness itself rides the Phase 1.9 watch thread).

use serde_json::{json, Value};
use tools::{Tool, ToolContent, ToolContext, ToolError, ToolOutput};

use super::process::resolve_under_root;
use super::{arg_str, error_output, json_output, ToolServices};
use crate::pha::sim::preflight::{PendingEdit, PreflightVerdict};

/// Rich soft-error output for a pre-flight Block (guide failure
/// shapes): no write happened; model gets detail + suggestion +
/// a small shadow excerpt around the first blocking line.
fn preflight_block_output(tool: &str, verdict: &PreflightVerdict, shadow: &str) -> ToolOutput {
    let mut object = json!({
        "status": "error",
        "error_type": verdict.block_error_type(),
        "tool": tool,
        "message": format!("pre-flight blocked: {}", verdict.block_detail()),
        "detail": verdict.block_detail(),
        "suggestion": verdict.block_suggestion(),
    });
    if let Some(line) = first_block_line(verdict) {
        object["line"] = json!(line);
        let excerpt: String = shadow
            .lines()
            .skip(line.saturating_sub(3))
            .take(5)
            .collect::<Vec<_>>()
            .join("\n")
            .chars()
            .take(500)
            .collect();
        object["shadow_content_preview"] = json!(excerpt);
    }
    ToolOutput::new(tool.to_string(), ToolContent::Json(object))
}

fn first_block_line(verdict: &PreflightVerdict) -> Option<usize> {
    match verdict {
        PreflightVerdict::Block { findings } => findings
            .iter()
            .find(|f| f.blocking)
            .and_then(|f| f.line)
            .map(|l| l.max(1) as usize),
        _ => None,
    }
}

/// Line normalization for one fuzzy stage (edit_file).
type LineNormalizer = fn(&str) -> String;

/// Result of applying an edit in memory (the pre-flight shadow
/// buffer, 4.7): the would-be file content plus the byte range of
/// the inserted replacement *in the shadow coordinates* (used to
/// scope syntax-error detection to the changed lines).
pub(crate) struct ShadowEdit {
    pub content: String,
    pub replace_range: std::ops::Range<usize>,
    pub stage: &'static str,
}

/// Replace the first occurrence of `old` in `content`:
/// stage 1 exact substring, stage 2 trailing-whitespace-insensitive
/// line match, stage 3 indentation-insensitive line match.
pub(crate) fn apply_edit_shadow(content: &str, old: &str, new: &str) -> Option<ShadowEdit> {
    if old.is_empty() {
        return None;
    }
    if let Some(pos) = content.find(old) {
        let mut updated = String::with_capacity(content.len() + new.len());
        updated.push_str(&content[..pos]);
        updated.push_str(new);
        updated.push_str(&content[pos + old.len()..]);
        return Some(ShadowEdit {
            content: updated,
            replace_range: pos..pos + new.len(),
            stage: "exact_match",
        });
    }
    let stages: [(&'static str, LineNormalizer); 2] = [
        ("trailing_whitespace", |line: &str| {
            line.trim_end().to_string()
        }),
        ("indent_insensitive", |line: &str| line.trim().to_string()),
    ];
    let content_lines: Vec<&str> = content.lines().collect();
    let old_lines: Vec<&str> = old.lines().collect();
    if old_lines.is_empty() || old_lines.len() > content_lines.len() {
        return None;
    }
    for (stage, normalize) in stages {
        let norm_old: Vec<String> = old_lines.iter().map(|l| normalize(l)).collect();
        let norm_content: Vec<String> = content_lines.iter().map(|l| normalize(l)).collect();
        if let Some(start) = norm_content
            .windows(norm_old.len())
            .position(|window| window == norm_old.as_slice())
        {
            let mut out: Vec<&str> = Vec::new();
            out.extend_from_slice(&content_lines[..start]);
            let new_lines: Vec<&str> = new.lines().collect();
            out.extend_from_slice(&new_lines);
            out.extend_from_slice(&content_lines[start + old_lines.len()..]);
            let mut rendered = out.join("\n");
            if content.ends_with('\n') && !rendered.ends_with('\n') {
                rendered.push('\n');
            }
            // Replacement offset in shadow coordinates: byte len of
            // the joined prefix lines plus their separators.
            let prefix_len = if start == 0 {
                0
            } else {
                content_lines[..start].join("\n").len() + 1
            };
            return Some(ShadowEdit {
                content: rendered,
                replace_range: prefix_len..prefix_len + new.len(),
                stage,
            });
        }
    }
    None
}

const EDIT_FILE: &str = "edit_file";

pub struct EditFileTool {
    services: ToolServices,
}

impl EditFileTool {
    pub fn new(services: ToolServices) -> Self {
        Self { services }
    }
}

impl Tool for EditFileTool {
    fn name(&self) -> &str {
        EDIT_FILE
    }

    fn execute(&self, arguments: &Value, ctx: &ToolContext) -> Result<ToolOutput, ToolError> {
        let (Some(path), Some(old_text), Some(new_text)) = (
            arg_str(arguments, &["path", "file_path"]),
            arg_str(arguments, &["old_text", "old_content"]),
            arg_str(arguments, &["new_text", "new_content"]),
        ) else {
            return Ok(error_output(
                EDIT_FILE,
                "validation",
                "edit_file requires 'path', 'old_text', and 'new_text' arguments",
                Some("Use get_file to read the exact current content first"),
            ));
        };
        let Some(abs_path) = resolve_under_root(&ctx.project_root, path) else {
            return Ok(error_output(
                EDIT_FILE,
                "validation",
                format!("path '{path}' escapes the project root"),
                None,
            ));
        };
        let content = match std::fs::read_to_string(&abs_path) {
            Ok(content) => content,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(error_output(
                    EDIT_FILE,
                    "not_found",
                    format!("File '{path}' does not exist"),
                    Some("Use create_file to create it, or check the path with list_files"),
                ));
            }
            Err(error) => return Err(ToolError::execution(error.to_string())),
        };
        let Some(shadow) = apply_edit_shadow(&content, old_text, new_text) else {
            self.services.preflight_gate.record_blocked(
                path,
                "content_not_found",
                &format!("old_text not found in '{path}' (tried exact and fuzzy matching)"),
            );
            return Ok(error_output(
                EDIT_FILE,
                "no_match",
                format!("old_text not found in '{path}' (tried exact and fuzzy matching)"),
                Some("Re-read the file with get_file and copy the exact text"),
            ));
        };
        // 4.7 pre-flight gate: judge the shadow before any write.
        let pending = PendingEdit::edit(path, &content, old_text, new_text);
        let verdict = self.services.preflight_gate.evaluate(&pending);
        if verdict.is_block() {
            return Ok(preflight_block_output(EDIT_FILE, &verdict, &shadow.content));
        }
        std::fs::write(&abs_path, &shadow.content)
            .map_err(|e| ToolError::execution(e.to_string()))?;
        let warned = matches!(verdict, PreflightVerdict::Warn { .. });
        self.services.preflight_gate.record_applied(path, warned);
        {
            let conn = self.services.lock_conn();
            let _ = self.services.read_cache.flush(&conn);
        }
        let added = new_text.lines().count();
        let removed = old_text.lines().count();
        let mut value = json!({
            "success": true,
            "path": path,
            "applied_stage": shadow.stage,
            // 4.7: the pre-flight syntax gate parsed the shadow;
            // reaching the write means it was clean in the changed lines.
            "syntax_valid": true,
            "diff_summary": format!("+{added} -{removed} lines"),
        });
        if warned {
            value["preflight_warnings"] = verdict.warnings_json();
        }
        Ok(json_output(EDIT_FILE, value))
    }
}

const CREATE_FILE: &str = "create_file";

pub struct CreateFileTool {
    services: ToolServices,
}

impl CreateFileTool {
    pub fn new(services: ToolServices) -> Self {
        Self { services }
    }
}

impl Tool for CreateFileTool {
    fn name(&self) -> &str {
        CREATE_FILE
    }

    fn execute(&self, arguments: &Value, ctx: &ToolContext) -> Result<ToolOutput, ToolError> {
        let (Some(path), Some(content)) = (
            arg_str(arguments, &["path", "file_path"]),
            arg_str(arguments, &["content"]),
        ) else {
            return Ok(error_output(
                CREATE_FILE,
                "validation",
                "create_file requires 'path' and 'content' arguments",
                None,
            ));
        };
        let Some(abs_path) = resolve_under_root(&ctx.project_root, path) else {
            return Ok(error_output(
                CREATE_FILE,
                "validation",
                format!("path '{path}' escapes the project root"),
                None,
            ));
        };
        if abs_path.exists() {
            self.services.preflight_gate.record_blocked(
                path,
                "already_exists",
                &format!("File '{path}' already exists"),
            );
            return Ok(error_output(
                CREATE_FILE,
                "already_exists",
                format!("File '{path}' already exists"),
                Some("Use edit_file to modify it, or get_file to read it"),
            ));
        }
        // 4.7 pre-flight gate: the whole content is the changed region.
        let pending = PendingEdit::create(path, content, false);
        let verdict = self.services.preflight_gate.evaluate(&pending);
        if verdict.is_block() {
            return Ok(preflight_block_output(CREATE_FILE, &verdict, content));
        }
        if let Some(parent) = abs_path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| ToolError::execution(e.to_string()))?;
        }
        std::fs::write(&abs_path, content).map_err(|e| ToolError::execution(e.to_string()))?;
        let warned = matches!(verdict, PreflightVerdict::Warn { .. });
        self.services.preflight_gate.record_applied(path, warned);
        {
            let conn = self.services.lock_conn();
            let _ = self.services.read_cache.flush(&conn);
        }
        let mut value = json!({
            "success": true,
            "path": path,
            "lines_written": content.lines().count(),
        });
        if warned {
            value["preflight_warnings"] = verdict.warnings_json();
        }
        Ok(json_output(CREATE_FILE, value))
    }
}
