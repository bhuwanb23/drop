//! Layer 2 EXECUTE system prompt (~155 tokens) + Layer 5 template.
//!
//! The shortest phase prompt by design: EXECUTE is the working
//! phase and every token of system prompt displaces code content.
//! The ordered read-edit-test pattern prevents blind editing; the
//! placeholder and scope rules are pre-emptive instructions against
//! known failure patterns.

pub const EXECUTE_SYSTEM: &str = r"Phase: EXECUTE — apply the ValidatedEditPlan. Follow the plan strictly.

For each node in topological_order:
1. Use get_entity to read the current content before editing.
2. Use edit_file to apply the change.
3. Use run_tests targeting the node's covering_tests.
4. If tests pass: move to the next node.
5. If tests fail: fix the failing code, not the tests.

Rules:
- Edit only entities in the ValidatedEditPlan. No scope expansion.
- After every edit: run the covering tests. Do not skip tests.
- If you see an error: classify its source first. Environment errors require no code edit.
- Do not write placeholder code (todo!(), unimplemented!(), pass-only bodies, lorem ipsum).
- Do not rewrite code you were not asked to change.
- When all nodes are complete and tests pass: call task_complete.
- If you are about to repeat an action you already took: stop and re-read the plan.";

/// Layer 5 for EXECUTE. Markers filled by the assembler with the
/// plan summary, execution order, and current-node details.
pub const EXECUTE_TASK_CONTEXT_TEMPLATE: &str = r"CURRENT NODE ({CURRENT_NODE_INDEX} of {NODES_TOTAL}):
  Entity: {CURRENT_NODE_ENTITY}
  File: {CURRENT_NODE_FILE}
  Change: {CURRENT_NODE_CHANGE_DESC}
  Tests: {CURRENT_NODE_TESTS}
{ENTITY_SIGNATURE_LINE}
{TEST_STATUS_LINES}
{BUDGET_NOTE}
{EDIT_FAILURE_LINE}
{TASK_COMPLETE_REJECTION_LINE}
{CYCLIC_GROUP_NOTE}
{CREATE_FILE_NOTE}
{SIM_NOTE}
COMPLETED:
{COMPLETED_NODES}
REMAINING AFTER THIS:
{REMAINING_NODES}";
