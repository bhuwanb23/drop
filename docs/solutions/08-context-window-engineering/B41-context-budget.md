# B41 · Context Window Entropy — Solution

Severity: CRITICAL. Category: 8 Context window engineering. Language: Rust (whole category).

## Problem

- 84% of multi-step agent tasks fail after 15 consecutive loops (source estimate).
- Two causes at once:
  - Attention dilution: more tokens means more noise. Earlier decisions compete with tool chatter.
  - State drift: the agent's idea of where it is differs from reality. It re-edits fixed entities, re-reads files, contradicts its own plan.
- Compaction must run early. Gemini CLI triggers at 50% of the window. Late compaction risks quality cliffs.

## Solution: Proactive Context Budget Manager (PCBM)

Treat context like heap memory. Every region has an owner, a size limit, and an eviction path.

### Regions

| Region | Priority | Evictable | Pinned |
| --- | --- | --- | --- |
| SystemPrompt (cached prefix) | Critical | no | yes |
| PinnedConstraints (governance rules) | Critical | no | yes |
| CompactionGist | Critical | no | no |
| ProjectMemory | High | on recompact | no |
| TaskPlan | High | if plan done | no |
| EntityBodies | High | per entity | no |
| ActiveDiff | Medium | on commit | no |
| RecentToolResults | Low | first | no |
| ScratchpadRef (pointer only) | High | no | no |

Priorities: Critical > High > Medium > Low. Never evict pinned regions.

### Budget per phase (see B44)

Orient 8K, Plan 12K, Execute 16K, Verify 4K. Warn threshold 0.50, mandatory compaction at 0.80.

### Allocation and eviction

- On allocate: if over budget, evict the lowest-priority evictable regions first.
- Still short -> return InsufficientBudget error.
- Render order: pinned first, then priority high to low.

### Compaction trigger rules

1. 15+ consecutive turns -> force stop: compact and checkpoint.
2. Utilization >= 0.80 -> compact now (with numbers).
3. Utilization >= 0.50 -> warn and monitor.
4. State drift score >= 0.7 -> compact now.

### State drift score (0..1, not token-based)

- Re-reads of already cached files: +0.15 each, cap 0.3.
- Entity edited 3+ times without test evidence: +0.2 each.
- Turn progress ahead of plan progress by 0.3+: +0.25.
- Cap at 1.0.

## Impact (source estimates)

Proactive compaction keeps the agent below the quality cliff. Target near 0% failure past 15 loops.
