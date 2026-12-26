# B04 · Termination Lag — Solution

Severity: CRITICAL (most underappreciated). Category: 1 Token and cost.

## Problem

- 38–82% of good runs solve the task on the first edit.
- Agents then waste 35–60% of remaining steps.
- 1–8% undo their own correct patch.

## Solution: Confidence-gated early termination with test evidence

Not early stopping. Use confidence-gated continuation: keep going only if evidence says the task is not done.

### Post-Edit Verification Gate (PEVG)

1. Find targeted tests via the graph for the edited entities. Run them (timeout 30s). Not the full suite.
2. Run lint and typecheck on changed files.
3. Compute confidence from:
   - tests pass
   - tests exist
   - lint clean
   - types valid
   - edit matches plan (similarity > 0.8)
   - no new failures
4. Decide:
   - >= 0.85: STOP with "verified complete"
   - >= 0.6: ASK user to verify
   - < 0.6: CONTINUE with the weakest reason

```
post_edit_gate(edit, task):
  tests = graph.find_tests_for(edit.modified_entities)
  test_res = sandbox.run(tests, timeout=30s)
  lint = lint(edit.files)
  types = typecheck(edit.files)
  conf = confidence({tests_pass, tests_existed, lint_clean,
                     types_valid, edit_matches_plan, no_new_errors})
  if conf >= 0.85: return STOP
  elif conf >= 0.6: return ASK_USER
  else: return CONTINUE(lowest_signal)
```

## Key insight

Detect success, do not predict failure. Prediction and restart was shown to be worse than continuing.

## Blocked anti-patterns

1. Polishing after tests pass.
2. Undoing a correct patch (use "verified" memory).
3. Running the full suite five times (use graph-selected tests).

## Savings

- 35–60% less post-solution waste. On a 20-step session: 7–12 steps cut.

## Note

Thresholds 0.85 and 0.6 are proposed values, not measured.
