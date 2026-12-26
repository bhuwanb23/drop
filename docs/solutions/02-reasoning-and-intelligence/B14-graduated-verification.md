# B14 · Excessive Post-Solution Verification — Solution

Severity: MEDIUM-HIGH. Category: 2 Reasoning and intelligence.

## Problem

- Agents keep verifying after the solution is correct.
- Median termination lag: 16 steps, 35% normalized.
- This is the polishing side of B04 (B04 covers undoing a correct patch).

## Solution: Graduated Verification Protocol (GVP)

1. Level 1 (after every edit): run graph-selected covering tests. If fail -> continue editing.
2. Level 2 (once, after Level 1 passes): run the full suite. If fail -> fix new failures. If pass -> task complete, stop here.
3. If Level 2 already passed: hard stop. Inject: full suite passed at turn N; task is complete; do not make more edits.

```
run_verification_protocol(cp, task):
  l1 = run(graph.find_covering_tests(cp.modified_entities))
  if not l1.all_pass: return CONTINUE_EDITING(l1)
  if not session.full_suite_run_since_last_edit:
    l2 = run(full_suite); session.full_suite_run_since_last_edit = True
    if not l2.all_pass: return FIX_REGRESSIONS(l2.new_failures)
    return TASK_COMPLETE
  return FORCE_STOP(cp.summary)
```

## Blocked after Level 2 passes

- More file reads ("let me double-check")
- Refactoring ("this could be cleaner")
- Re-running tests "one more time"
- More exploration ("maybe I missed something")

The harness intercepts these actions after completion and injects a hard stop.
