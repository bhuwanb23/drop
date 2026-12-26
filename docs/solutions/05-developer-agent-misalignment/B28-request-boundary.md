# B28 · Self-Initiated Overreach — Solution

Severity: CRITICAL. Category: 5 Developer-agent misalignment.

## Problem

- 33,000-PR study: rejected PRs are larger and touch more files. "Unwanted features" is a top non-merge reason.
- Models learned from training that thorough and comprehensive = good PR. Beyond scope, that causes rejection.
- Scope comes from the request, not from the agent's idea of "better."

## Solution: Request-Bounded Action Authorization (RBAA)

### 1. Extract intent from the request

Example: "Fix the timeout error in the user API endpoint".

- action_type: fix | add | refactor | remove | investigate
- symptom: timeout error
- scope words: user API endpoint
- resolve entities and files via graph (B11): api/users.py get_users, get_user_by_id
- not_requested: refactors, new features, style work, type hints elsewhere, docs, other endpoints

### 2. Build a boundary

- Primary scope: the requested entities and files.
- Dependency scope: only entities the fix must change (for example callers that break on a signature change).
- Forbidden scope: everything else. Not listed, just enforced.

### 3. Authorize every action

- Target in primary -> allowed.
- Target in dependency -> allowed, with parent noted.
- Else classify the overreach:
  - IMPROVEMENT (rename, style, type hints, docstring on unrelated code): block softly, message says not in scope.
  - UNDISCOVERED_DEPENDENCY: ask for a one-line reason; the user decides.
  - Other: hard block.

### Overreach patterns

1. "While I'm here" improvement on non-primary entities.
2. New feature with no dependency path to the request.
3. Cascade refactor of neighbors of the fix.
4. Tests for code unrelated to the fix.

### PR size guard

| Action type | Max files | Max entities | Max additions |
| --- | --- | --- | --- |
| fix | 3 | 8 | 50 |
| add | 5 | 15 | 200 |
| refactor | 8 | 20 | 150 |
| investigate | 0 | 0 | 0 |

Warn when a limit is passed: "touching N files for a fix (typical merged PR <= 3). Consider splitting."

## Impact (source estimate)

Overreach blocked at harness level. PR size guided by merge-rate data.
