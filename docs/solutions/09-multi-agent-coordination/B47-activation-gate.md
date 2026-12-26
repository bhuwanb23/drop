# B47 · Multi-Agent Saturation Threshold — Solution

Severity: HIGH. Category: 9 Multi-agent coordination. Form: design only, no code.

## Problem

- Most tasks do not need more than one agent. Past the saturation point, more agents make results worse.
- Gains are highest when one agent plateaus below 45% performance. If one agent reaches 80%+, extra agents add noise.
- About 95% of development work is single-agent work: bug fixes, small features, refactors, focused checks (source estimate).
- Wrong default: "bigger task, more agents." Right default: one agent first.

## Solution: Conditional Multi-Agent Activation (CMAA)

Multi-agent starts only if all three conditions hold at once. If one fails, stay single-agent.

### Condition 1: The task is parallel

- The TDG (B22, B46) must produce at least two subtasks with no shared entities and no edge between them.
- A fully sequential TDG gets no benefit from more agents.
- Decided from the graph and dependencies, not from task size or a feeling of complexity.
- A large sequential refactor stays single-agent. A moderate feature with two separate modules may qualify.

### Condition 2: One agent is shown to struggle

- This is evidence from the current run, not a guess.
- Signs: hit the turn limit, loop detected more than once, or PEVG confidence below 0.45 across several checkpoints.
- Slow but steady progress does not qualify.
- Start single-agent and escalate only after repeated failure in the real run.

### Condition 3: Subtasks are truly independent

- No shared entity edits.
- No shared test suite that makes one agent's test run disturb another.
- No shared config or migration files that must apply in order.
- Check from the graph. Example: agent A edits `auth/session.py`, agent B edits `auth/token.py`, both import `auth/base.py` -> not independent. Shared base means one change can break the other's assumptions.

### Decision path

1. Run single-agent first. Watch it.
2. If all three conditions hold -> turn on multi-agent.
3. Else stay single-agent and try, in order:
   - reset context to the last good checkpoint
   - escalate to a stronger model tier
   - split the task into sequential subtasks, each with a fresh context
   - narrow the scope

The sequential subtask path is the answer for most complex tasks. One agent plus fresh context resets is simpler, easier to debug, and has no coordination cost. Parallel agents are for tasks that sequential work cannot finish in a reasonable budget.

### Hard cap

Maximum 3 parallel workers. This is a fixed rule, not a guideline. Past that, coordination cost exceeds the gain.

## Impact (source estimates)

About 95% of tasks stay single-agent with zero coordination cost. Multi-agent turns on only with evidence. The 3-worker cap prevents saturation.
