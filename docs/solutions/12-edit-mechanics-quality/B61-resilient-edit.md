# B61 · Diff/Patch Application Brittleness — Solution

Severity: MEDIUM-HIGH. Category: 12 Edit mechanics and code quality. Form: design only, no code.

## Problem

- The edit step is the most error-prone tool call in the agent loop. str_replace has about a 13% error rate; read and search are under 1% (source estimates).
- 77% of str_replace failures: the old text is not in the file.
- Exact string match fails 20–30% of the time in real repos. Two spaces vs four, a missing newline, single vs double quotes.
- Patch failures: line numbers drift from a stale view or miscount; context lines differ on a paraphrased comment or a blank line.
- git apply and plain string replace treat all of these as hard failure. The model burns turns retrying.
- Worse: a patch that applies but is syntactically broken lands on disk and breaks build, tests, and the next turn.
- OpenHands: 17 of 32 steps had string-replace errors (source estimate).

## Solution: Resilient Fuzzy Edit Engine (RFEE)

### Principle: edit application is infrastructure

The model should not even know a whitespace mismatch happened. The harness fixes mechanical failures. Only a real logical miss goes back to the model.

### Format decision

Accept both unified diff (GPT-style) and str_replace blocks (Claude-style). Normalize both into context-anchored hunks (regions found by surrounding text, not line numbers). Line numbers change; context is stable.

### Freshness check (Stage 0)

Before any edit: compare the file's current hash with the hash when the model last read it.
- Different -> the model has a stale view. Inject the current file and ask the model to restate the edit. Do not retry the same edit.

### Fallback cascade (in order, stop at first clear match)

1. Exact match: old text present byte for byte.
2. Whitespace-normalized: collapse whitespace runs, strip trailing spaces, CRLF -> LF. Keep indentation: re-indent the replacement to the matched region.
3. Quote-normalized: single vs double quotes where the language treats them the same.
4. Fuzzy context anchor: take N lines before and after the target, slide a window over the file, score by edit distance. Apply if under threshold.
5. AST node anchor: for structured languages (Tree-sitter: Rust, Python, TS, Go, Java), find the node the model named (for example a function body) and replace its byte range. No dependence on whitespace.
6. All failed: inject the current file, say which stage failed and why, ask the model to restate with fresh context. Never ask for the same retry.

### Atomic apply with a shadow buffer

- Render the whole patched file in memory first.
- Parse the buffer with Tree-sitter. Syntax error -> discard buffer, return failure. The disk file is untouched.
- All hunks must anchor. Any failure aborts the whole patch. No half-applied file.
- Only a valid buffer is written to disk.

### After the edit lands

- Recompute the file hash; update the read cache (B02).
- Reindex the changed file in the graph (B01).
- Record the actual diff in the action trace (B38), not the intended diff.
- Run the syntax check from pre-flight (B13).

## Impact (source estimates)

20–30% exact-match failure drops near zero. Standard str_replace gives 86% accuracy and about 35 seconds per file because of recovery turns (source estimate). Staged fallback removes most recovery turns. Most fixes take under 1ms and cost no model tokens.
