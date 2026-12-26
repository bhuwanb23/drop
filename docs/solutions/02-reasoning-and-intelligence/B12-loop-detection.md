# B12 · Infinite Loops / Stuck Behavior — Solution

Severity: HIGH. Category: 2 Reasoning and intelligence.

## Problem

- Repeated actions cascade: edit x4, scroll_down x4, read_file x5 with no state change.
- Step repetition is 15.7% of MAST failures.

## Solution: Multi-layer loop detection with strategy-forcing recovery

### Layer 1: Action hashing

- Normalize each (tool, args) action; hash it.
- Exact cycle: same hash 3+ times in a window of 10.
- Semantic cycle: 5+ semantically similar actions (embedding, threshold 0.85).
- Oscillation: A-B-A-B pattern in the last 6 actions.

Loop types to catch: timeout loops, exact cycles, semantic cycles, zombie loops (zero reasoning tokens), hard loops (repeated failed shell commands).

### Layer 2: Progress metrics

Track each turn:
- files changed
- change in passing tests
- errors resolved
- new entities read
- plan items done

No progress in 3 turns (no file change, no test gain, no errors resolved) -> treat as loop.

### Recovery: three-level escalation

1. First loop: inject a strategy prompt. State one new hypothesis for why the last try failed, then use a different method. List blocked actions.
2. Second loop: cancel the plan. Require a new TaskPlan with a different root-cause hypothesis.
3. Third loop: escalate to the user. Include the last good checkpoint, what was tried, and a suggested next step.

### Protect good cycles

- Edit -> test -> edit -> test (TDD) is healthy. Do not block it.
- Blind editing (edit, edit, edit with no test) is bad. Flag it.
