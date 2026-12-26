# B45 · No Cross-Session Memory — Solution

Severity: HIGH. Category: 8 Context window engineering. Language: Rust.

## Problem

- Agents start each session from zero. They forget yesterday's bug, last week's architecture decision, and stated preferences.
- Sources: some agents have no memory; others have multi-tier extraction.
- HERMES keeps memory tiny and cache-friendly: two bounded Markdown files, frozen at session start, so mid-session writes do not break the prompt cache. Recall uses deterministic SQLite FTS5 search (BM25 + trigram). No LLM calls.
- Production lesson (ai-memory, Rust): existing tools had reindex bugs, data loss, and broken hooks. A single Rust binary with Markdown + SQLite/FTS5 + auto-capture + handoff solved it.
- Open problem: tie memory to git rollback. Revert a commit -> revert the memory derived from it. Quarantine poisoned memory.

## Solution: Git-Anchored Project Memory Store (GAPMS)

### Design choices

1. Single Rust binary. One SQLite file `.agent/agent.db`. No remote KV.
2. Deterministic retrieval with FTS5 BM25. Embeddings optional (opt-in plugin).
3. Git-anchored: each memory stores a commit hash. Reverted commit -> memory marked invalid.
4. Cache-friendly: memory is a frozen snapshot at session start. Writes go to disk mid-session.

### Memory categories

Convention, Architecture, BugHistory, UserCorrection, Decision, SessionContinuity.

### Entry fields

memory_id, project_id, category, rule, source, priority (1 absolute, 2 strong, 3 preference), scope (global | file:path | module:name), git_commit_hash, created_at, violation_count, is_valid, invalidated_reason.

### Tables

- memories
- memories_fts_index (FTS5: rule, category)
- session_continuity (last summary, open threads, next steps, last checkpoint, last git hash)
- compaction_gists (B42)
- archived_tool_results (B42)

### Session start (frozen snapshot, ~550 tokens)

- Always load: conventions (top 10), architecture (top 5), session continuity.
- Task-relevant: bugs for likely files (3), user corrections on this topic (5), decisions on this topic (3).

### Session end

- Auto-save user corrections (highest signal) and session continuity (100–200 token summary).
- Propose inferred conventions for user approval (confidence 0.7).

### Git anchor check

At session start, list commits referenced by memory. If a commit is no longer reachable -> mark those memories invalid and report the count.

### Retrieval

`search(query, category?, limit)` uses FTS5 MATCH, filters is_valid=1 and project_id, orders by rank. No LLM call.

## Impact (source estimates)

Cross-session recall drops from 5–20K tokens to ~550. No repeated mistakes. Memory stays correct after git reverts.
