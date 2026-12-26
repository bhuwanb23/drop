# B10 · Strategic Misalignment — Solution

Severity: HIGH. Category: 2 Reasoning and intelligence.

## Problem

Three failure types look the same from outside but need different fixes:

- Strategic misalignment: wrong approach.
- Local-optima stagnation: right approach, poor execution, stuck.
- Execution errors: right approach, bad mechanics.

## Solution: Pre-Edit Plan Anchor with Codebase Validation

The plan is a typed, queryable structure. The harness checks it against the real codebase before the first edit.

### Plan schema

```
TaskPlan {
  task_id, task_description, root_cause_hypothesis,
  strategy: fix | refactor | feature | debug,
  edit_plan: [{ file, entity, change_type: modify|add|delete,
               reason, expected_effect }],
  verification_plan: { tests_to_run, lint_check, typecheck,
                       acceptance_criteria },
  out_of_scope: [...],
  estimated_tokens,
  strategy_fingerprint            // hash of approach, for loop detection
}
```

### Validate before execution

For each edit item:
- File and entity must exist in the graph.
- Entity community must match the task community.

If errors exist, reject the plan and make the agent revise it before any edit.

```
validate_plan(plan):
  for item in plan.edit_plan:
    if not graph.entity_exists(item.file, item.entity): errors.push(ENTITY_NOT_FOUND)
    if graph.community_of(item.entity) != graph.infer_task_community(plan.task_description):
      errors.push(POSSIBLE_WRONG_LOCATION)
  return PLAN_REJECTED(errors) if errors else PLAN_APPROVED(plan)
```

This catches wrong file or wrong abstraction layer at zero run cost.

### Plan anchor injection

Inject a compact block every turn:

```
[TASK PLAN - ACTIVE]
Strategy: Fix null check in auth middleware
Target: src/middleware/auth.ts -> validateToken()
Out of scope: all except validateToken() and its direct callers
Verification: npm test -- --testPathPattern=auth
Remaining edits: 1 of 2
```

This stops drift to nearby problems.
