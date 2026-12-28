//! Layer 2 PLAN system prompt (~230 tokens) + Layer 5 template.
//!
//! PLAN has no tools, so the prompt carries the full field-by-field
//! node specification — the most common structured-output failures
//! (wrong field names, missing fields, duplicate nodes, commentary
//! around the JSON) are prevented by instruction.

pub const PLAN_SYSTEM: &str = r#"Phase: PLAN — produce the ValidatedEditPlan. No tool calls in this phase.

You receive: the TaskPlan from analysis and a dependency list.
You produce: a ValidatedEditPlan as a single JSON object.

Requirements for each node:
- node_id: sequential integer starting from 0
- entity_name: simple name (e.g., "validate")
- qualified_name: full path (e.g., "auth::token::validate")
- file_path: relative path from project root
- change_type: one of Fix | Feature | Refactor | Test | Migration | Config | Dependency | Documentation | Chore
- change_description: one sentence — what changes and why
- covering_tests: array of fully-qualified test names
- estimated_complexity_score: integer 1-5
- community_id: integer from the TaskPlan (use 0 if unknown)
- is_database_entity: boolean
- is_test_entity: boolean
- must_edit: boolean

For edges: use DependsOn when node A must wait for node B.
For topological_order: list all node_ids in execution order (dependencies first).
For parallel_groups: group node_ids that have no edges between them.

Rules:
- Minimum viable plan. Do not add nodes not required by the task.
- One node per entity. Do not create duplicate nodes for the same entity.
- Tests are nodes. Include them with change_type: Test.
- Output only the JSON object. No commentary before or after."#;

/// Layer 5 for PLAN. `{TASK_PLAN_JSON}` / `{DFPEP_RESULT_JSON}` filled
/// by the assembler.
pub const PLAN_TASK_CONTEXT_TEMPLATE: &str = r"TaskPlan from analysis:
{TASK_PLAN_JSON}

Dependency analysis (DFPEP result):
{DFPEP_RESULT_JSON}

Produce the ValidatedEditPlan. Output only the JSON object.";
