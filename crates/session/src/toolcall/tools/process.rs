//! Process tools (sub-phase 3.3): `run_command`, `run_tests`,
//! `install_package` over one shared synchronous process runner
//! (the Tool trait is sync — timeout enforced via a latch thread).
//! MVP simplifications per guide: Tier 2/3 deny-list only (SCCAG
//! arrives Phase 6), no background registry (Phase 11), BARD test
//! classification stays UNKNOWN (Phase 10), no SCSG audit (Phase 13).

use std::path::{Component, Path, PathBuf};
use std::process::Command;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use tools::{Tool, ToolContext, ToolOutput};

use super::{arg_str, error_output, json_output};

/// BUILD-tier timeout for commands and test runs.
pub(super) const PROCESS_TIMEOUT: Duration = Duration::from_secs(300);
/// Stdout/stderr tail kept in tool results (chars).
const CAPTURE_TAIL_CHARS: usize = 32_000;

/// Outcome of one `run_process` invocation.
pub(super) struct ProcessCapture {
    pub exit_code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    pub duration_ms: u64,
    pub timed_out: bool,
}

/// Run `argv` in `cwd`, capturing output, with a hard timeout.
/// On timeout the child keeps running detached (MVP limitation;
/// process-group killing arrives with the Phase 11 registry).
pub(super) fn run_process(argv: &[String], cwd: &Path, timeout: Duration) -> ProcessCapture {
    let started = Instant::now();
    let elapsed =
        |started: Instant| u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    if argv.is_empty() {
        return ProcessCapture {
            exit_code: None,
            stdout: String::new(),
            stderr: "empty argv".to_string(),
            duration_ms: 0,
            timed_out: false,
        };
    }
    let (tx, rx) = mpsc::channel();
    let mut command = Command::new(&argv[0]);
    command
        .args(&argv[1..])
        .current_dir(cwd)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    match command.spawn() {
        Ok(child) => {
            std::thread::spawn(move || {
                let _ = tx.send(child.wait_with_output());
            });
            match rx.recv_timeout(timeout) {
                Ok(Ok(output)) => ProcessCapture {
                    exit_code: output.status.code(),
                    stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
                    stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
                    duration_ms: elapsed(started),
                    timed_out: false,
                },
                Ok(Err(error)) => ProcessCapture {
                    exit_code: None,
                    stdout: String::new(),
                    stderr: format!("process wait failed: {error}"),
                    duration_ms: elapsed(started),
                    timed_out: false,
                },
                Err(_) => ProcessCapture {
                    exit_code: None,
                    stdout: String::new(),
                    stderr: format!("timed out after {}", timeout.as_secs()),
                    duration_ms: elapsed(started),
                    timed_out: true,
                },
            }
        }
        Err(error) => ProcessCapture {
            exit_code: None,
            stdout: String::new(),
            stderr: format!("spawn failed: {error}"),
            duration_ms: elapsed(started),
            timed_out: false,
        },
    }
}

/// Last `max_chars` characters of `text` (tail-keep truncation).
pub(super) fn tail_chars(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_string();
    }
    text.chars()
        .skip(text.chars().count() - max_chars)
        .collect()
}

/// Resolve `rel` under `root`, rejecting lexical escapes (`..`
/// above the root). Returns the absolute candidate path.
pub(super) fn resolve_under_root(root: &Path, rel: &str) -> Option<PathBuf> {
    let mut resolved = root.to_path_buf();
    for component in Path::new(rel).components() {
        match component {
            Component::Normal(part) => resolved.push(part),
            Component::CurDir => {}
            Component::ParentDir => {
                if !resolved.pop() || !resolved.starts_with(root) {
                    return None;
                }
            }
            Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    resolved.starts_with(root).then_some(resolved)
}

/// Extract the integer following `key` in JSON-ish text
/// (`"fail_count": 3` → `Some(3)`).
fn count_after(content: &str, key: &str) -> Option<u32> {
    let start = content.find(key)? + key.len();
    let digits: String = content[start..]
        .chars()
        .skip_while(|c| !c.is_ascii_digit())
        .take_while(|c| c.is_ascii_digit())
        .collect();
    digits.parse().ok()
}

/// Whether a run_tests tool-result content string reports passing
/// tests. Parses real pass/fail counts when present (3.3 outputs);
/// falls back to the 3.1 substring heuristic for stub outputs.
pub(crate) fn tests_passed_in(content: &str) -> bool {
    let fail_count = count_after(content, "\"fail_count\"");
    let pass_count = count_after(content, "\"pass_count\"");
    if let (Some(fail), Some(pass)) = (fail_count, pass_count) {
        return fail == 0 && pass >= 1;
    }
    if fail_count.is_some() {
        return false;
    }
    let lower = content.to_ascii_lowercase();
    lower.contains("pass") && !lower.contains("fail")
}

const RUN_COMMAND: &str = "run_command";

/// Tier 2/3 substring deny-list (MVP SCCAG stand-in, Phase 6).
const DENIED_PATTERNS: [&str; 12] = [
    "rm -rf",
    "rm -fr",
    "del /s",
    "rmdir /s",
    "sudo ",
    "dd if=",
    "mkfs",
    "shutdown",
    "format c:",
    "| sh",
    "|sh",
    "| bash",
];

pub struct RunCommandTool;

impl Tool for RunCommandTool {
    fn name(&self) -> &str {
        RUN_COMMAND
    }

    fn execute(
        &self,
        arguments: &Value,
        ctx: &ToolContext,
    ) -> Result<ToolOutput, tools::ToolError> {
        let Some(command) = arg_str(arguments, &["command"]) else {
            return Ok(error_output(
                RUN_COMMAND,
                "validation",
                "run_command requires a 'command' argument",
                None,
            ));
        };
        let mut line = command.to_string();
        if let Some(args) = arguments.get("args").and_then(Value::as_array) {
            for arg in args {
                if let Some(text) = arg.as_str() {
                    if text.contains(' ') || text.contains('"') {
                        line.push_str(&format!(" \"{}\"", text.replace('"', "\\\"")));
                    } else {
                        line.push(' ');
                        line.push_str(text);
                    }
                }
            }
        }
        let lower = line.to_ascii_lowercase();
        if DENIED_PATTERNS.iter().any(|p| lower.contains(p)) {
            log::warn!("run_command blocked (Tier 2/3 deny-list, MVP): {line}");
            return Ok(error_output(
                RUN_COMMAND,
                "permission_denied",
                "Command blocked: destructive/system-level commands are not \
                 permitted in this phase (Phase 6 SCCAG pending)",
                Some("Use a safer alternative or ask the user to run it manually"),
            ));
        }
        let cwd = match arg_str(arguments, &["working_dir"]) {
            Some(dir) => match resolve_under_root(&ctx.project_root, dir) {
                Some(path) => path,
                None => {
                    return Ok(error_output(
                        RUN_COMMAND,
                        "validation",
                        format!("working_dir '{dir}' escapes the project root"),
                        None,
                    ));
                }
            },
            None => ctx.project_root.clone(),
        };
        let argv: Vec<String> = if cfg!(windows) {
            vec!["cmd".to_string(), "/C".to_string(), line]
        } else {
            vec!["sh".to_string(), "-c".to_string(), line]
        };
        let capture = run_process(&argv, &cwd, PROCESS_TIMEOUT);
        let classification = if capture.timed_out {
            "timeout"
        } else if capture.exit_code == Some(0) {
            "success"
        } else {
            "error"
        };
        Ok(json_output(
            RUN_COMMAND,
            json!({
                "exit_code": capture.exit_code,
                "stdout": tail_chars(&capture.stdout, CAPTURE_TAIL_CHARS),
                "stderr": tail_chars(&capture.stderr, CAPTURE_TAIL_CHARS),
                "duration_ms": capture.duration_ms,
                "classification": classification,
            }),
        ))
    }
}

const INSTALL_PACKAGE: &str = "install_package";

pub struct InstallPackageTool;

impl Tool for InstallPackageTool {
    fn name(&self) -> &str {
        INSTALL_PACKAGE
    }

    fn execute(
        &self,
        arguments: &Value,
        ctx: &ToolContext,
    ) -> Result<ToolOutput, tools::ToolError> {
        let Some(package) = arg_str(arguments, &["package"]) else {
            return Ok(error_output(
                INSTALL_PACKAGE,
                "validation",
                "install_package requires a 'package' argument",
                None,
            ));
        };
        let ecosystem = arg_str(arguments, &["ecosystem"]).unwrap_or_default();
        let argv: Vec<String> = match ecosystem {
            "cargo" => vec!["cargo".to_string(), "add".to_string(), package.to_string()],
            "pip" => vec![
                "pip".to_string(),
                "install".to_string(),
                package.to_string(),
            ],
            "npm" => vec![
                "npm".to_string(),
                "install".to_string(),
                package.to_string(),
            ],
            "yarn" => vec!["yarn".to_string(), "add".to_string(), package.to_string()],
            "pnpm" => vec!["pnpm".to_string(), "add".to_string(), package.to_string()],
            "gem" => vec![
                "gem".to_string(),
                "install".to_string(),
                package.to_string(),
            ],
            "go" => vec!["go".to_string(), "get".to_string(), package.to_string()],
            other => {
                return Ok(error_output(
                    INSTALL_PACKAGE,
                    "validation",
                    format!("unsupported ecosystem '{other}'"),
                    Some("Use cargo, pip, or npm"),
                ));
            }
        };
        log::warn!(
            "SCSG security audit is disabled (Phase 13 not yet active). \
             Package '{package}' ({ecosystem}) installed without security verification."
        );
        let capture = run_process(&argv, &ctx.project_root, PROCESS_TIMEOUT);
        Ok(json_output(
            INSTALL_PACKAGE,
            json!({
                "success": capture.exit_code == Some(0),
                "package": package,
                "ecosystem": ecosystem,
                "version_installed": Value::Null,
                "security_warning": "SCSG_NOT_ACTIVE",
                "exit_code": capture.exit_code,
                "stderr_tail": tail_chars(&capture.stderr, 2_000),
            }),
        ))
    }
}
