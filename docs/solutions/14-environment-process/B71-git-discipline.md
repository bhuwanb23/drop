# B71 · Git Operation Quality Degradation — Solution

Severity: MEDIUM. Category: 14 Environment and process. Form: design only, no code.

## Problem

- B37 covers dangerous git actions that destroy state. B71 covers safe actions that leave history hard to review, audit, or revert.
- Failure modes: empty commit messages ("fix", "update"), mixed-concern commits, commits on protected branches, staging the user's uncommitted work, template PR text.
- The cited study of 33,000 agent PRs (source estimate) finds that unmerged PRs are larger and touch more files.

## Solution: Git Discipline Enforcement System (GDES)

### Principle: git history is documentation, held to the same standard as code

### Git constraints

Add a GIT_DISCIPLINE group to the intent alignment constraint registry (B28–B32). It is compaction-invariant.

Project-level, read at session start:

- Commit message format from the last 20 commits (Conventional Commits if 70% or more follow it, source estimate).
- Protected branches from remote rules; default to `main`, `master`, `production`, `release/*`.
- Branch naming pattern from remote branches (feature/, fix/, release/).
- Squash policy and review rules from remote settings, CONTRIBUTING.md, or CODEOWNERS.

Session-level, read at session start:

- Current branch and protection status, detached HEAD state, existing stashes.
- Uncommitted user changes and staged files before any agent action.

### Protected work registry

- At session start, record every uncommitted user hunk: path, line range, content, hash. Store in SQLite. Update it if the user edits during the session (file watcher).
- Before any stage: compare the index with the agent's own edit record from the EIL (B61). Never stage a hunk the agent did not write.
- Same file, mixed hunks: stage only the agent's hunks by range.
- The registry is authoritative. A check runs even if the agent believes it staged only its own work.

### Commit protocol

1. **Scope check**: use graph communities (B01–B03) to test that staged changes cover one topic. If they span topics, propose a split with the file groups and wait for the developer. Never split silently.
2. **Message**: use a `type(scope): description` template filled from harness data.
   - type: fix, feat, refactor, test, deps, docs, chore.
   - scope: graph community or module of the changed entities.
   - description: one constrained model sentence (72 chars max) from task and entity names.
   - body: what and why, from the action trace.
   - footer: issue links and breaking-change notes.
3. **User work check**: remove any protected hunk from staging before commit.
4. **Branch check**: protected branch -> block and propose `{type}/{short-task-slug}`. Detached HEAD -> block and propose the same branch. Behind remote on task files -> warn to rebase.
5. **Pre-commit gate**: the verification stack (B48) must have run on the staged changes with no open BLOCKER. The B13 pre-flight check applies here.

### Pull request template

Mandatory sections, filled from harness data:

- Summary: one model paragraph on what and why, tied to the issue, not the implementation.
- Changes: per component, from the action trace, no model writing.
- Test evidence: counts from the verification package (tests run, passed, added, coverage change).
- Related issues: from task text and commit footers.
- Review notes: from TETIS findings, ESCE layers, and any user scope overrides.

## Impact (source estimates)

Mixed commits and generic messages become blocked or rewritten. User hunks are never staged. PR text is built from trace data. Estimates come from the source, not from measurements.
