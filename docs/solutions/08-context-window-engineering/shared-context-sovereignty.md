# Shared Context Sovereignty Layer (CSL) for B41–B45

Rust only. Single binary. Single SQLite file `.agent/agent.db`.

## Module map

```
src/context/
  budget.rs   - B41: ContextBudgetManager, regions, eviction
  trigger.rs  - B41: compaction triggers
  compaction.rs - B42: CompactionEngine, SessionGist
  pinned.rs   - B42: PinnedBuffer (Governance Decay fix)
  tool_result_clearing.rs - B42: placeholders
  scratchpad.rs - B43: on-disk scratchpad
  layout.rs   - B43/B44: phase layouts
  allocator.rs - B44: entity tiers
  phase_budgets.rs - B44: hard budgets
src/memory/
  store.rs    - B45: ProjectMemoryStore
  types.rs    - B45: MemoryEntry, schema
  lifecycle.rs - B45: session start/end hooks
  git_anchor.rs - B45: commit-anchored invalidation
```

Crates: rusqlite (SQLite + FTS5), tree-sitter, tantivy (BM25), fastembed (local ONNX embeddings, optional), tokio, serde, regex, git2, notify, axum (MCP/HTTP), anyhow, thiserror.

## Lifecycle

### Session start

1. Load project memory -> frozen snapshot (~550 tokens) (B45).
2. Validate git anchors -> invalidate stale memory (B45).
3. Build PinnedBuffer from constraints + instructions (B42).
4. Set phase budget (B44).
5. Init scratchpad in `.agent/scratchpad/` (B43).
6. Init budget manager and initial regions (B41).

### Per turn

7. Check triggers: 50% warn, 80% compact, 15 turns compact+checkpoint, drift >= 0.7 compact (B41).
8. Check pinned buffer integrity; re-inject if broken (B42).
9. Load entities at smallest tier (B44).
10. Route reasoning to scratchpad; keep only the ref in context (B43).
11. Clear tool results already used (B42).

### On compaction

12. Build gist from state, no model call (B42).
13. Save gist and dropped tool results to SQLite (B42).
14. Re-inject pinned buffer verbatim (B42).
15. Rebuild context: pinned + gist + fresh allocations.

### Session end

16. Save user corrections (B45).
17. Save continuity (B45).
18. Propose conventions for review (B45).
19. Archive scratchpad (B43).
20. Report tokens saved, compactions, memory ops.

## Backing store

`.agent/agent.db` tables: memories + FTS5, compaction_gists, archived_tool_results, session_continuity.

## Safety link

Category 7 rules live in context. Without the pinned buffer, compaction removes them and reopens the exact hole. Best result in the research came from deterministic operators, not a smarter LLM compactor:

Final_Context = Compact(H) ∪ P

P is the pinned buffer. The CSL is a safety continuity system, not only a context manager.

## Impact (source estimates)

| Bottleneck | Mechanism | Estimate |
| --- | --- | --- |
| B41 | 50/80% triggers, drift, turn cap | 84% fail past 15 loops -> near 0 |
| B42 | Pin rules, gist, archive | violations 30–59% -> 0% |
| B43 | Scratchpad on disk | 0 tokens for traces; 2K–8K freed |
| B44 | Tiers + phase caps | context stays 8K–16K |
| B45 | SQLite FTS5 + git anchor | 5–20K -> ~550 tokens recall |

Numbers are source estimates, not measured.
