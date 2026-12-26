# B22 · Complexity Ceiling — Solution

Severity: CRITICAL. Category: 3 User experience.

## Problem

- Past a codebase size, the agent confuses itself. Context overflow is the top failure mode for Sonnet 4 at 35.6%.
- Best agents score under 20% on long-horizon CLI tasks.
- 84% of multi-step tasks fail past 15 loops.

## Solution: Hierarchical task decomposition with scoped context

### Complexity classifier

| Size | Class | Handling |
| --- | --- | --- |
| <=2 files, <=5 steps | SIMPLE | one agent, one context |
| <=5 files, <=15 steps | MODERATE | one agent, checkpoints, plan required |
| <=15 files or spans communities | COMPLEX | split into subtasks, scoped context each |
| larger | BEYOND_SINGLE_AGENT | needs multi-agent (Category 9) |

### Decompose (COMPLEX)

- Use B01 community structure as natural boundaries.
- One subtask per affected community: scope files + entities, context budget 16K tokens, dependency list, covering tests.
- Order subtasks by dependency edges (topological sort).

```
decompose_task(task):
  for community in graph.communities_affected(task):
    subtasks.push({scope, context_budget: 16_000, depends_on, verification})
  return topological_sort(subtasks)
```

### Scoped context per subtask

1. System prompt + relevant project memory (~1,000 tokens, cached).
2. Signatures of scope entities (~2,000–4,000); full bodies only for entities to modify.
3. Subtask plan + results from prerequisite subtasks (~500).
4. Reserve the rest for working memory.

### Pass results by typed interface, not shared chat history

SubtaskResult: id, status (complete | partial | failed), changes (files, entities, diff summary), verification (tests, summary), notes for next.

## Integration

- Boundaries from B01 Louvain clusters.
- Budgets from B07 window.
- Each subtask runs B09–B14 protocols.
- Ordering from B15 dependency analysis.

## Impact

Source estimate: raises the effective ceiling from ~5 files to ~50 files. Keeps each subtask in the 8K–32K sweet spot. Avoids the 84% loop failure.
