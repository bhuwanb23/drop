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

/// PLAN-A step instructions (sub-phase 3.5), appended to the system
/// prompt for the constraints-extraction structured call.
pub const PLAN_A_STEP: &str = "PLAN STEP A — Extract constraints.\n\n\
Before designing the edit plan, identify all constraints that must hold after the change.\n\
For each constraint note: its type (scope, type_contract, business_rule, \
style_convention, process_rule, or security_rule), the specific invariant, \
and where you found evidence of it (code comment, test assertion, function signature).\n\
Output a constraints list as JSON: \
{\"constraints\": [{\"constraint_type\": \"type_contract\", \"description\": \"...\", \"evidence\": \"...\"}]}.\n\
After the constraints list, stop. Do not propose the edit plan yet. Output only the JSON object.";

/// PLAN-B step instructions (3.5); `{DFPEP_ENTITY_LIST}` is filled
/// by the step runner before the call.
pub const PLAN_B_STEP: &str = "PLAN STEP B — Validate the approach.\n\n\
The proposed approach is: edit these entities in this order:\n{DFPEP_ENTITY_LIST}\n\n\
For each constraint from Step A (given in the preceding user message): does editing \
these entities in this order preserve the constraint? If not, what must be added \
to or changed in the approach?\n\
Output validation results as JSON: {\"validation_passed\": bool, \"violations\": \
[{\"constraint_type\": \"...\", \"constraint_description\": \"...\", \"violation\": \"...\", \
\"required_correction\": \"...\"}], \"approved_approach\": {\"entity_list\": [...], \"notes\": [...]}}.\n\
After the validation output, stop. Output only the JSON object.";

/// PLAN-C instruction (3.5), sent as a user message before the
/// structured call; markers filled by the step runner.
pub const PLAN_C_STEP: &str = "PLAN STEP C — Produce the ValidatedEditPlan.\n\n\
Approved entity list: {APPROVED_ENTITY_LIST}\n\
Constraints to satisfy:\n{CONSTRAINT_SUMMARY}\n\n\
For each entity, create one TDG node. Add DependsOn edges where one entity must \
be edited before another. Place independent entities in the same parallel_group.\n\
Output only the ValidatedEditPlan JSON object. No text before or after.";

/// Simple-task combined step (3.5): A+B+C in one interaction.
pub const PLAN_COMBINED_STEP: &str = "Produce the ValidatedEditPlan directly \
(constraints and approach validation are implicit in this single step): first \
silently check the change against obvious constraints — type signatures callers \
depend on, business rules in comments/tests, security invariants — then output \
the ValidatedEditPlan JSON object. No text before or after.";
