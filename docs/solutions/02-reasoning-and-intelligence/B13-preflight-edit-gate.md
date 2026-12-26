# B13 · Cascading Edit Failures — Solution

Severity: HIGH. Category: 2 Reasoning and intelligence.

## Problem

- 1,185 of 2,294 task instances (51.7%) have 1+ failed edits.
- Cascading failed edits cause 23.4% of extra failures. A structurally bad edit makes the next edit fail too.

## Solution: Pre-Flight Edit Validation Gate

Check each edit before it hits disk. Target: <500ms.

### Phases

1. Syntax (Tree-sitter, <50ms): block on errors.
2. Lint changed lines only (<200ms): block on blocking errors.
3. Typecheck modified entities (<500ms if fast): warn only, in case the edit is partial.
4. Frozen entity check: warn if the edit touches an entity that passed tests at a checkpoint.

```
pre_flight_validate(edit):
  if tree_sitter.parse(edit.new).has_errors: return REJECT(SYNTAX)
  if lint(diff_lines_only).blocking: return REJECT(LINT)
  if fast_typecheck(edit.entities).errors: return WARN(TYPE)
  if touches_frozen(edit): return WARN(FROZEN_ENTITY)
  return APPROVED(edit)
```

Use `--pre` mode (check before apply), not after. The edit never reaches the filesystem broken.

Evidence from source: without lint, all 3 runs added a new skill but left stale hardcoded counts elsewhere. With a pre-commit check, the first commit failed with exact lines and the true count; the agent fixed all, 0 of 2 failures after.

### Failure-class memory

- Record each failure class: same tool + same rule or error code.
- From the second time, run the cheap check that catches it first, before expensive checks.

### Reject budget

- Max 2 regeneration attempts per edit.
- Third failure of the same type -> escalate to user.

### Lint-fix loop fix

- Run checks only on files named in the failing log, not the full suite.
