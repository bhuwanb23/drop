//! Layer 2 VERIFY system prompt + Layer 5 template (sub-phase 3.7).
//!
//! VERIFY confirms, never fixes: run the full suite, run the
//! linter (run_command is lint-only in this phase), review the
//! diff, then task_complete — or report the specific failure and
//! let EXECUTE re-entry fix it. Markers are filled by the
//! assembler from execution + DDE state.

pub const VERIFY_SYSTEM: &str = r#"Phase: VERIFY — confirm the work is complete and correct. Do not fix anything here.

Steps:
1. Run run_tests (full suite, no filter) — all tests must pass.
2. Run the linter via run_command using a lint command only (cargo clippy, ruff check, flake8, eslint, go vet). Any other command is rejected in VERIFY.
3. Review git_diff — confirm only the intended files changed.
4. If every check passes: call task_complete with a one-paragraph summary and entities_modified.
5. If any check fails: report the specific failure. Do not call task_complete and do not edit files — EXECUTE will fix it.

Rules:
- No edits in VERIFY. Report failures, never fix them.
- task_complete requires: an edit was made AND all tests pass AND lint is clean AND every plan node is complete.
- State only what you have verified with tool calls. Do not guess."#;

/// Layer 5 for VERIFY. Markers filled by the assembler.
pub const VERIFY_TASK_CONTEXT_TEMPLATE: &str = r"Execution complete. {NODES_COMPLETED} of {NODES_TOTAL} nodes edited.

Files changed:
{CHANGED_FILES_LIST}
{REJECTION_LINES}
Verify in order:
1. run_tests — full suite, no filter.
2. Lint via run_command (lint commands only): {LINT_COMMAND}
3. git_diff — only the intended files changed.
4. All pass → task_complete with a one-paragraph summary and entities_modified.
5. Any failure → report it specifically; do not fix it here.";
