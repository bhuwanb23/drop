# B49 · Debugging Multi-Agent Failures — Solution

Severity: HIGH. Category: 9 Multi-agent coordination. Form: design only, no code.

## Problem

- Multi-agent runs fail at handoffs. Agent A's output is valid by A's rules. B reads it differently. C never gets it.
- The failure often looks like a code bug, not a coordination fault. Finding the agent, turn, and handoff takes a rebuild of the whole run.
- This is the problem distributed tracing was made for. The same model fits agent handoffs.
- Safety needs non-negotiable rules too: one shared spec with acceptance criteria, one worktree per agent, gates that block unsafe merges.

## Solution: Structured Handoff Trace with Span-Based Attribution (SHTSBA)

### Span model (OpenTelemetry-style, for agent handoffs)

Every action that can be a handoff is a traced span with:
- span ID and parent span ID (builds a trace tree)
- agent identity (worker or phase)
- action type and target entity
- input state: git hash, entity signatures from the graph
- output state: git hash, what changed, evidence produced
- verification result: did the output meet the contract?
- timing

The trace tree attributes a later failure to its root span. If B's integration test fails, the trace shows what A handed off (diff, signatures at that moment) and whether B's use matched it.

### Handoff record (atomic unit of coordination)

Not a message. A git-anchored record in the shared SQLite DB:
- commit hash of the finished subtask (exact-revision receipt)
- contract fulfilled: input received vs output produced
- evidence: test names and results, SAST and lint status
- interface changes: old and new signature for each changed entity. This is the most common cause of later failures.
- "valid for": the downstream subtasks allowed to use this handoff

"Valid for" prevents C from using A's output when C must wait for B's integration.

### Semantic conflict detector (pre-merge)

Before a merge, query the graph for callers of each changed entity. If A changed `validate_user()` and B changed a caller of it, that is a semantic conflict even with a clean diff. Output: which entities overlap, the kind of overlap (caller/callee, shared type, shared config), and what check proves compatibility.

### Failure attribution pipeline (walk back from the failure)

1. Find the failing test or assertion.
2. Map it to its entity via the graph.
3. Find the span that last changed that entity.
4. Read that span's handoff record. Did the output match the contract?
5. Find the downstream span that used the handoff. Did it read the output correctly?
6. Classify:

| Finding | CooperBench name | Meaning |
| --- | --- | --- |
| Producer failure | commitment failure | Output did not meet contract |
| Consumer failure | expectation failure | Consumer read output wrong |
| Contract failure | communication failure | Contract was ambiguous |

Each class has its own repair path. The trace makes the class clear instead of a guess.

### Coordination overhead budget

Count tokens spent on handoff records, contracts, semantic conflict checks, and merges. Hard cap: 15% of total session tokens.

If overhead passes 15%, the task was split too finely. Fix: merge two subtasks into one, do not tune handoffs. Too much splitting is as harmful as none.

## Impact (source estimates)

Handoff failures find their agent, turn, and contract break in under a minute. Semantic conflicts caught before merge. Over-splitting detected by the cost budget.
