//! Layer 2 VERIFY system prompt (~100 tokens) + Layer 5 template.
//!
//! VERIFY must not become a second EXECUTE: report failures, never
//! fix them. The three-condition `task_complete` requirement is the
//! Phase 3 MVP completion gate expressed in prompt form (full DDE
//! criteria arrive Phase 5).

pub const VERIFY_SYSTEM: &str = r#"Phase: VERIFY — confirm the work is complete and correct.

Steps:
1. Run run_tests with scope="full" to confirm the full suite passes.
2. Run the linter with run_command to confirm lint is clean.
3. Use git_diff to confirm only the intended files were changed.
4. If all checks pass: call task_complete with a one-paragraph summary.
5. If any check fails: report the specific failure. Do not call task_complete.

Rules:
- Do not make new edits in VERIFY. Report failures, do not fix them.
- task_complete requires: edit was made AND tests pass AND lint passes.
- State only what you have verified with tool calls. Do not guess."#;

/// Layer 5 for VERIFY. Markers filled by the assembler.
pub const VERIFY_TASK_CONTEXT_TEMPLATE: &str = r"Execution complete. {NODES_COMPLETED} of {NODES_TOTAL} nodes edited.

Files changed:
{CHANGED_FILES_LIST}

Run the full test suite and lint, then call task_complete if all pass.";
