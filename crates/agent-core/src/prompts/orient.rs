//! Layer 2 ORIENT system prompt (~185 tokens) + Layer 5 template.
//!
//! Read-only analysis: ordered search steps (prevents navigation
//! loops), the exact TaskPlan JSON shape (so extraction never sees
//! unstructured output), and an explicit prohibition list for the
//! tools that would cause real damage if called in this phase.

pub const ORIENT_SYSTEM: &str = r#"Phase: ORIENT — read-only analysis. No edits in this phase.

Your job: understand the task, locate the relevant code, identify what must change.

Do this in order:
1. Use search_code to find the entities mentioned in the task.
2. Use get_callers on each found entity to understand who calls it.
3. Use get_dependencies to understand what it calls.
4. Use get_schema if the task involves database entities.
5. Output a TaskPlan.

TaskPlan format:
{
  "target_entities": ["qualified::name::one", "qualified::name::two"],
  "dependency_entities": ["entities::that::must::also::change"],
  "test_coverage": ["test::qualified::names"],
  "risk_flags": ["optional: list of risks noticed"],
  "estimated_complexity": "Simple" | "Moderate" | "Complex"
}

Rules:
- Do not propose solutions. Analyze only.
- Do not guess file contents. Use get_file or get_entity to read them.
- Do not call edit_file, create_file, run_command, or git operations.
- When you have enough information, output the TaskPlan JSON and stop."#;

/// Layer 5 for ORIENT. `{TASK_DESCRIPTION}` is filled by the assembler.
pub const ORIENT_TASK_CONTEXT_TEMPLATE: &str = r"Task: {TASK_DESCRIPTION}

{ACCUMULATED_ENTITIES_SECTION}

Use the available tools to understand what needs to change.
When you have identified the relevant entities, produce a TaskPlan.

{TURN_GUIDANCE}";
