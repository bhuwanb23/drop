# B06 · Harness-Level Token Waste — Solution

Severity: CRITICAL. Category: 1 Token and cost.

## Problem

- Harness controls: system prompt replay, history replay, tool schema broadcast, retrieval payload size, retry triggers.
- Writer Agent Harness: −41% cost, −44% time, −38% tokens, quality parity, +82% quality/dollar.

## Solution: Efficiency-first harness architecture

### 1. Stable prefix caching

- Hash system prompt + tool schemas -> cache key.
- Same hash as last turn -> server cache hit (0 extra tokens).
- Rule: system prompt changes only at session init or mode switch. Never mid-conversation.

### 2. Scoped tool schemas

Expose only tools for the current phase, not all 20+ each turn.

| Phase | Tools | Schema tokens |
| --- | --- | --- |
| Exploration | graph_query, search, read_entity | ~300 |
| Editing | edit_file, create_file, delete_lines | ~200 |
| Verification | run_test, lint, typecheck | ~200 |
| Git | commit, diff, branch | ~200 |

Savings: ~1,500–3,500 tokens per turn x 20 turns = 30,000–70,000 per session.

### 3. Incremental history compaction (CodeMEM-based)

Classify each turn: decision | exploration | edit | verification | noise.

- Keep: decision summary, edit diff summary, verification result.
- Compress or drop: exploration, noise.
- Fit to budget.

CodeMEM: +12.2% instruction following for current turn, +11.5% session, 2–3 fewer rounds.

```
compact_history(history, budget):
  classify each turn
  keep decision.summary, edit.diff_summary, verification.result_only
  drop exploration, noise
  return fit_within(budget)
```

### 4. Failure-categorized retry

Classify each failure first:

| Category | Action | Max retries |
| --- | --- | --- |
| environment | fix environment, do not retry edit | 0 |
| syntax | retry with correction | 1 |
| logic | replan, do not retry same fix | — |
| tool | retry tool call | 2 |
| model | retry generation | 1 |

Total session retry budget: 5. Then escalate to user.
