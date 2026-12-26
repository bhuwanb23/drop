# B42 · Compaction-Induced Amnesia — Solution

Severity: HIGH. Category: 8 Context window engineering. Language: Rust.

## Problem

- Compaction silently drops rules the agent obeyed while they were visible. The same agent then breaks them later.
- This is Governance Decay. It hits safety rules, task decisions, constraints, bug history, architecture.
- Why: summarizers treat policy text as low-value boilerplate and drop it.
- Data: across 1,323 episodes, violations go from 0% with the policy in context to 30% after one compaction, up to 59% on some models (source estimate).
- Decay is 8.3x larger for soft company policies than for hard safety rules.
- Constraint pinning works: exempting rules from compaction brings violations back to 0% for ~47 tokens per re-injection.

The fix is not better summaries. It is structured eviction by content type.

## Solution: Structured Compaction with Governance Pinning (SCPGP)

### Three tracks

- **Track A Pinned Buffer**: never compacted, re-injected verbatim after every compaction. ~47–120 tokens. Holds project constraints (B29), instruction anchor (B30), scope summary (B28), safety tier rules (B37). The model cannot change it.
- **Track B Session Gist**: harness-generated, deterministic, no model call. ~400–800 tokens.
- **Track C Dropped**: old tool outputs, reasoning traces, resolved turns, dead-end exploration. Archived in SQLite and retrievable on demand.

### Session Gist fields

- TaskGist: description, plan steps, completed steps, current step, confidence (B04), strategy.
- EntityGist per entity: id, file, status (Planned | Edited | Verified | Skipped), edit count, last test result, frozen flag (B09).
- EvidenceGist: tests run, passed, failed, lint pass, typecheck pass, last checkpoint id, last git hash.
- ScopeGist: authorized files, entities, dependency files.
- ContinuityGist: immediate next action, open questions, blockers, turns since last checkpoint.

### Compaction steps

1. Build gist from session state (deterministic).
2. Persist gist to `compaction_gists`; archive tool outputs to `archived_tool_results`.
3. Rebuild context: pinned buffer first and verbatim, then gist, then fresh allocations.
4. Nothing from Track C enters the new context.

### Pinned integrity check

Run before each model call. Look for required phrases. If missing -> re-inject.

### Tool-result clearing (light compression)

After the agent has used a tool result, replace it with a short placeholder.
- Read: file name, line count, key entities. Content archived.
- Test: passed/total, failed names, call id.
- Search: query, count, top hit.
- Example: 800 tokens -> ~30 tokens. No model call.

## Impact (source estimates)

Violation rate 30–59% -> 0%. No amnesia on constraints, decisions, or task state. Also protects the Category 7 safety layer on long runs.
