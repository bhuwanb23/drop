# B07 · Context Accumulation Bloat — Solution

Severity: HIGH. Category: 1 Token and cost.

## Problem

- Reasoning traces, tool schemas, sub-agent prompts, transcripts add up each turn.
- Past 15 loops, 84% of tasks fail.

## Solution: Sliding window with checkpoints

### Target layout (~16K active tokens)

| Part | Tokens |
| --- | --- |
| System prompt (cached) | ~700 |
| Task + plan | ~500 |
| Entity cache (graph) | ~4,000 |
| Compacted history | ~3,000 |
| Last 3 tool results | ~2,000 |
| Current turn space | ~5,800 |

### Checkpoint protocol

At every 5th turn, or at 80% of budget:

- Save: turn, task state, decisions, modified files with diffs, latest test results, active entities, failed approaches.
- Replace older history with a ~500-token checkpoint summary plus the last 3 raw turns.
- Store checkpoint in SQLite for recovery.

```
create_checkpoint(session):
  cp = {turn, task_state, decisions, files_modified, test_results,
        entities_in_scope, failed_approaches}
  session.history = [cp.to_summary(), ...history.last(3)]
  store_in_sqlite(cp)
```

### CodeMEM forgetting check

- CodeMEM keeps repository context and session memory. AST selector keeps useful contexts; AST detector finds memory conflicts.
- After each compaction, check that every entity modified by the agent is still referenced. If not, re-inject its signature.

## Result

Active context stays near 16K regardless of session length.
