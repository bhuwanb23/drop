# B26 · Multi-Agent Coordination Loss — Solution

Severity: MEDIUM-HIGH. Category: 4 Harness and infrastructure.

## Problem

- Orchestrator summarizes context for the worker; worker summarizes results back.
- Each summary hop drops detail: names, edge cases, exact errors.
- Source: 36.9% of multi-agent failures come from coordination. Inter-agent misalignment is the second-largest MAST group.
- Saturation hits at 45%: more agents add noise, not speed.
- Our phased harness is single-agent. Multi-agent is only for COMPLEX+ tasks with independent subtasks.

## Solution: Typed Contract Coordination (TCC)

Agents pass typed contracts, not summaries. Exact data moves between agents.

### When multi-agent turns on

- <= MODERATE: single agent, phased harness.
- COMPLEX: split into subtasks. If 2+ independent (no deps), run them in parallel. Else run in order with one agent.
- BEYOND_SINGLE_AGENT: coordinated multi-agent.

Rule: multi-agent is the exception. Single agent handles 80%+ of tasks.

### Subtask contract

Input (no summary):
- scope: files, full entity refs, actual entity bodies, exact dependency edges
- constraints: scope boundary (B19), conventions (B20), token and turn budgets
- verification: exact test commands, lint/type flags, acceptance criteria

Output (no summary):
- status: complete | partial | failed | blocked
- changes: exact unified diff, entities modified/created/deleted
- evidence: CompletionEvidence (B17)
- interface_changes: entity, old signature, new signature, callers to update
- blockers: type (dependency | ambiguity | environment), description, needs

Why it works: nothing is paraphrased. The contract carries the exact code, diff, and test results.

### Orchestrator role: router and merger, not reasoner

1. Dispatch: topological sort; run parallel batches.
2. Merge: if a worker failed, retry or escalate. If it changed an interface, refresh dependent subtasks with the new body and add a must-update item. Reindex changed files in the graph.
3. Verify: final integration check on merged diffs and union of tests.

The orchestrator never summarizes code.

### Coordination budget

- max 3 parallel workers
- max 8 subtasks; more -> escalate to user
- coordination overhead cap: 15% of tokens. Above cap, fall back to sequential single-agent.

## Integration

- Decomposition from B22.
- Contract vocabulary from B01 graph entities.
- Each worker runs the full B25 harness.
- Evidence from B17. Scope from B19.

## Impact (source estimates)

No summary loss. Coordination under 15% of tokens. Multi-agent only when it helps. No saturation past 3 workers.
