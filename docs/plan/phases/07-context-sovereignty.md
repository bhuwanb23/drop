# Phase 7 — Context Sovereignty Layer (CSL)

Goal: context never grows without limit. Compaction never loses critical state. PinnedBuffer survives every compaction. Project memory lasts across sessions.

| Sub-phase | What gets built |
| --- | --- |
| 7.1 | ContextBudgetManager: typed slots (System, PinnedConstraints, TaskPlan, EntityCache, History, ToolResults, Working) with size limits |
| 7.2 | Entropy tracker: signal_ratio + stale_count + duplicate_count give Healthy, Elevated, Warning, or Critical |
| 7.3 | Structured compaction: build all 5 gists with no model call. Triggers at 50%, 80%, 15 turns, and state drift. |
| 7.4 | PinnedBuffer re-injection: check injection after compaction, track violation rate |
| 7.5 | ESSODR scratchpad: reasoning traces on disk at `.agent/scratchpad/`, 15-token reference in context |
| 7.6 | GAPMS (project memory): SQLite FTS5 BM25 lookup, frozen snapshot at session start, clear on new git commit |

## Phase 7 gate

- A 30-turn session compacts without losing TaskPlan, constraints, or evidence.
- GAPMS returns useful memory from an earlier session in under 50 ms (source estimate).
- PinnedBuffer rules are obeyed after compaction (0% violation rate).

## Related files

- `../README.md` — plan overview.
- `../../spec/context-gists.md` — five gist types.
- `../../architecture/breakdown/layers/04-context-sovereignty.md` — CSL design.
