# B31 · False Completion Claims — Solution

Severity: CRITICAL. Category: 5 Developer-agent misalignment.

## Problem

- Agent says "done" at 80%: form built but submit untested, endpoint added but never called, function changed but callers not updated.
- Different from B17: B17 is fake test output. B31 is honest belief that the task is done when it is not.
- Evidence-required completion (B17) blocks the false claim. It does not fix the false belief.

## Solution: Definition-of-Done Engine (DDE)

Build completion criteria from the plan and the graph, not from the model.

### Criteria types

1. Entity edited: every planned entity was changed.
2. Caller updated: for each interface change, every depth-1 caller was edited or marked compatible.
3. Tests pass: covering tests for modified entities pass. If none exist, add a warning: "no tests cover X".
4. Lint and typecheck pass on changed files.
5. Acceptance criteria from the user; these need user confirmation.

```
generate(task, graph):
  for step in task.edit_plan: add ENTITY_EDITED
  for interface change: add CALLER_UPDATED for each caller
  for modified entity: add TESTS_PASS or NO_TEST_COVERAGE warning
  add LINT_PASS
  for each acceptance criterion: add ACCEPTANCE (needs user)
```

### Completion gate (before any "done" claim)

- Evaluate each criterion from session state.
- Any FAIL -> cannot claim done; continue editing with the failed list.
- Any NEEDS_USER -> ask the user to verify.
- All pass -> COMPLETE, still show warnings.

### Developer report

```
Status: COMPLETE
[ok] Edit get_users - added query timeout
[ok] Edit get_user_by_id - added query timeout
[ok] Update list_users (caller)
[ok] Tests pass: 3/3
[ok] Lint pass
[warn] No test covers the timeout error path
Changes: 3 files, +12 -4
```

## Impact (source estimate)

False done becomes structurally impossible: the harness accepts a done claim only when all criteria pass.
