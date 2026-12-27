# Phase 15 — Multi-Agent Coordination

Goal: the agent can start parallel workers when a task splits cleanly. Coordination works. It falls back to single-agent when coordination fails.

| Sub-phase | What gets built |
| --- | --- |
| 15.1 | CMAA gate: 3 checks: TDG has 2+ parallel groups, single agent struggled (PEVG < 0.45), subtasks share zero entity edits |
| 15.2 | Git worktree isolation: `git worktree add` per worker, separate file state |
| 15.3 | CIA typed contract exchange: JSON contracts and git commit hash receipts. No natural-language messages between agents. |
| 15.4 | Conflict detection: HARD (same entity, ask the user), SOFT (same file, different entity, run in order), NONE (different files, run at once) |
| 15.5 | DTAMA tracing: session → subtask → handoff spans. Attribution: failing test → entity → span → handoff → producer, consumer, or contract fault. |
| 15.6 | Fallback rule: 2 HARD conflicts OR coordination overhead over 15% means abort multi-agent, go back to single-agent in order |
| 15.7 | VFEP L5+ integration check across subtasks |

## Phase 15 gate

- A task with 3 independent TDG parallel groups starts 3 workers.
- Each worker runs in its own git worktree.
- A HARD conflict is shown to the developer.
- Single-agent mode resumes cleanly after multi-agent stops.

## Related files

- `../README.md` — plan overview.
- `../../architecture/breakdown/layers/14-multi-agent.md` — multi-agent layer.
- `../../solutions/09-multi-agent-coordination/` — B46–B49.
