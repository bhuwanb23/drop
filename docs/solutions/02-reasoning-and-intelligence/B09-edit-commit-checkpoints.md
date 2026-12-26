# B09 · Coherence Collapse — Solution

Severity: CRITICAL. Category: 2 Reasoning and intelligence.

## Problem

- 60–69% of failures on SWE-Agent and OpenHands reach and edit the correct functions yet still give wrong patches.
- Coherence Collapse is 39.7% of 914 Edit-Quality failures = 22.6% of all SWE-Agent failures. It is not long-context loss.
- In 5 cases, the agent made a patch identical to the gold patch mid-run, then destroyed it later. An edit-commit checkpoint recovered all 5 in the SWE-bench Docker harness.
- Two subtypes need different fixes:
  - Coherence Collapse: an agent-loop problem. Fix with edit-commit checkpoints and trajectory summaries.
  - Semantic Error: a code-generation-quality problem. Fix with test-driven refinement and multi-sample selection.
- Strained coherence is detectable: a trajectory judge flags it with 94% precision at 83% through the run.

## Solution: Test-Triggered Edit-Commit Checkpoint System (TECCS)

Checkpoint on test success, not on time or turn count.

### Checkpoint record

```
checkpoint_id, turn, patch_hash (sha256), files_modified,
test_snapshot {command, result pass|fail, duration_ms, output_hash},
lint_clean, typecheck_clean, confidence_score 0..1, frozen
```

### Freeze protocol

1. AST parse changed files (<100ms). If syntax errors -> reject.
2. Run graph-found covering tests (timeout 30s).
3. If all pass:
   - Create frozen checkpoint. Store it.
   - Inject into context: checkpoint frozen at turn N, patch hash, tests passed, do not edit these files unless tests fail later.
4. If new regressions:
   - Roll back to the last frozen checkpoint if one exists.
   - Else continue with test evidence.
5. If tests were already failing: continue.

```
post_edit_handler(edit, session):
  if ast_parse(edit.files).has_syntax_errors: return REJECT
  tests = graph.find_covering_tests(edit.modified_entities)
  res = sandbox.run(tests, timeout=30s)
  if res.all_pass:
    cp = create_checkpoint(edit, res, frozen=True)
    session.frozen_checkpoints.push(cp)
    inject_freeze_notice(cp)
    return FROZEN(cp)
  elif res.new_regressions:
    return ROLLBACK(session.frozen_checkpoints.last()) if any else CONTINUE_WITH_EVIDENCE(res)
  else:
    return CONTINUE(res)
```

### Early collapse detection (strained coherence)

Signals:
- re-editing a frozen file
- oscillating edits in a 5-edit window
- contradictions in reasoning steps
- a frozen test that passed before now fails

If the agent re-edits a frozen file or oscillates, inject a warning: the file passed tests at turn N; stop if tests still pass; roll back if tests regressed. Include both patch hashes and the checkpoint ID.

### Dual rollback: files and context

The codebase already has version control; the memory layer should use it. Each frozen checkpoint makes a git commit. Rollback means `git checkout <hash>`, not only resetting agent state.

```
rollback_to_checkpoint(cp_id):
  git.checkout(cp.git_commit_hash)          // files
  session.history = history[:cp.turn]       // context
  history.push(system note: rolled back + reason)
  session.read_cache.invalidate_after(cp.turn)
```

An aligned checkpoint bundles a git commit (or file snapshot) with the conversation checkpoint so both roll back together. Reverting a commit should also revert memory writes derived from it.

## Evidence

- All 5 gold-patch-then-destroyed cases recovered.
- This is the strongest evidence in the research for one architecture change.
