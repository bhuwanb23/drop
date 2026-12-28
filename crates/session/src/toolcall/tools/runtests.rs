//! `run_tests` tool (sub-phase 3.3; split from process.rs for the
//! ≤400-line file rule): project-runner detection (cargo/go/npm/
//! pytest), output parsing (full per-test for cargo, summary
//! counts elsewhere), BARD classification UNKNOWN until Phase 10.

use serde_json::{json, Value};
use tools::{Tool, ToolContext, ToolOutput};

use super::process::{run_process, tail_chars, PROCESS_TIMEOUT};
use super::{arg_str, error_output, json_output};

const RUN_TESTS: &str = "run_tests";

pub struct RunTestsTool;

impl Tool for RunTestsTool {
    fn name(&self) -> &str {
        RUN_TESTS
    }

    fn execute(
        &self,
        arguments: &Value,
        ctx: &ToolContext,
    ) -> Result<ToolOutput, tools::ToolError> {
        let root = &ctx.project_root;
        let mut targets: Vec<String> = Vec::new();
        if let Some(filter) = arg_str(arguments, &["filter"]) {
            targets.push(filter.to_string());
        }
        if let Some(list) = arguments.get("targets").and_then(Value::as_array) {
            targets.extend(
                list.iter()
                    .filter_map(Value::as_str)
                    .map(ToString::to_string),
            );
        }
        let argv: Vec<String> = if root.join("Cargo.toml").exists() {
            let mut argv = vec!["cargo".to_string(), "test".to_string()];
            if !targets.is_empty() {
                argv.push("--".to_string());
                argv.extend(targets);
            }
            argv
        } else if root.join("go.mod").exists() {
            let mut argv = vec!["go".to_string(), "test".to_string(), "./...".to_string()];
            if !targets.is_empty() {
                argv.push("-run".to_string());
                argv.push(targets.join("|"));
            }
            argv
        } else if root.join("package.json").exists() {
            let mut argv = vec!["npm".to_string(), "test".to_string()];
            if !targets.is_empty() {
                argv.push("--".to_string());
                argv.extend(targets);
            }
            argv
        } else if root.join("pyproject.toml").exists()
            || root.join("setup.py").exists()
            || root.join("pytest.ini").exists()
            || root.join("requirements.txt").exists()
        {
            let mut argv = vec!["pytest".to_string()];
            argv.extend(targets);
            argv
        } else {
            return Ok(error_output(
                RUN_TESTS,
                "no_test_runner",
                "No recognized test runner (Cargo.toml, go.mod, package.json, \
                 or Python markers) in the project root",
                Some("Use run_command to run the test suite manually"),
            ));
        };
        let capture = run_process(&argv, root, PROCESS_TIMEOUT);
        let (pass_count, fail_count, skip_count, results) = parse_test_output(&capture.stdout);
        let mut object = json!({
            "pass_count": pass_count,
            "fail_count": fail_count,
            "skip_count": skip_count,
            "results": results,
            "duration_ms": capture.duration_ms,
            "exit_code": capture.exit_code,
        });
        if capture.exit_code != Some(0)
            && object["results"].as_array().is_some_and(|r| r.is_empty())
        {
            let tail_source = if capture.stderr.trim().is_empty() {
                &capture.stdout
            } else {
                &capture.stderr
            };
            object["stderr_tail"] = json!(tail_chars(tail_source, 4_000));
        }
        Ok(json_output(RUN_TESTS, object))
    }
}

/// Counts + per-test results from cargo (full) or pytest (summary)
/// output. Other ecosystems degrade to summary counts only.
fn parse_test_output(stdout: &str) -> (u32, u32, u32, Vec<Value>) {
    let mut results: Vec<Value> = Vec::new();
    let mut summary: Option<(u32, u32, u32)> = None;
    for line in stdout.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("test ") {
            if let Some((name, outcome)) = rest.split_once(" ... ") {
                let status = match outcome.trim() {
                    "ok" => "passed",
                    "FAILED" => "failed",
                    "ignored" => "ignored",
                    _ => outcome.trim(),
                };
                results.push(json!({
                    "name": name.trim(),
                    "status": status,
                    "classification": "UNKNOWN",
                }));
            }
        } else if trimmed.starts_with("test result:") {
            summary = Some((
                count_before(trimmed, "passed"),
                count_before(trimmed, "failed"),
                count_before(trimmed, "ignored"),
            ));
        }
    }
    if let Some((passed, failed, ignored)) = summary {
        return (passed, failed, ignored, results);
    }
    if !results.is_empty() {
        let passed = results.iter().filter(|r| r["status"] == "passed").count();
        let failed = results.iter().filter(|r| r["status"] == "failed").count();
        let ignored = results.iter().filter(|r| r["status"] == "ignored").count();
        return (passed as u32, failed as u32, ignored as u32, results);
    }
    // pytest-style summary anywhere in the tail.
    let passed = count_before(stdout, "passed");
    let failed = count_before(stdout, "failed");
    let skipped = count_before(stdout, "skipped");
    (passed, failed, skipped, results)
}

/// Integer immediately before `keyword` (`3 passed` → `Some(3)`),
/// searching backward from the keyword's first occurrence.
fn count_before(text: &str, keyword: &str) -> u32 {
    let Some(pos) = text.find(keyword) else {
        return 0;
    };
    let prefix = &text[..pos];
    let digits: String = prefix
        .chars()
        .rev()
        .skip_while(|c| c.is_whitespace())
        .take_while(|c| c.is_ascii_digit())
        .collect::<String>()
        .chars()
        .rev()
        .collect();
    digits.parse().unwrap_or(0)
}
