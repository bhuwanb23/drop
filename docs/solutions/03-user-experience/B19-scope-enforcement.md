# B19 · Small Changes Breaking Everything — Solution

Severity: HIGH. Category: 3 User experience.

## Problem

- Agent makes "while I'm here" edits: refactors adjacent code, renames for style, "improves" working code.
- Each extra edit is a new chance for a regression.
- Source: rejected PRs are larger and touch more files. Small focused changes merge more.

## Solution: Scope Enforcement Engine (SEE)

### Scope boundary

Derived from the B10 plan and B15 impact map.

- in scope: files, entities, callers that must be updated, tests that must pass
- out of scope: everything else

### Check every proposed edit

1. File not in scope -> BLOCK (HIGH).
2. Entity in an in-scope file but not in plan or callers -> WARN (MEDIUM): is this a required dependency change?
3. Refactor edit during a non-refactor task -> WARN (MEDIUM): fix the bug only.
4. Diff 3x larger than expected -> WARN (LOW): is every change needed?

### "While I'm here" rules (system prompt)

- Fix only what the task asks.
- Do not rename for style.
- Do not refactor adjacent code.
- Do not add error handling to functions you are not changing.
- Do not clean up imports in files you touch for another reason.
- If you see an out-of-scope problem, put it in the completion report as a RECOMMENDATION, not as an edit.

### Diff size guard

| Task type | Max files | Max lines |
| --- | --- | --- |
| one-line-fix | 2 | 20 |
| bug-fix | 5 | 100 |
| feature | 10 | 500 |
| refactor | 20 | 1000 |

Warn when the diff passes the limit. Repeated violations feed B12 loop detection.

## Integration

- Boundary from B10 plan + B15 impact map.
- Diff size from B09 git checkpoints.
- Violations feed B12.

## Impact

Stops "while I'm here" regressions. Keeps diffs focused and reviewable.
