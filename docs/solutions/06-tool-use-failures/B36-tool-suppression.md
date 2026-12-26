# B36 · Unnecessary Tool Use — Solution

Severity: MEDIUM. Category: 6 Tool-use failures.

## Problem

- Model calls tools when the answer is already in context or memory.
- A 200-line re-read costs ~800 tokens of window space.
- Cause: the model has no reliable "already in context" signal, so it re-fetches.

## Solution: Context-Aware Tool Suppression (CATS)

Runs before dispatch, after schema validation.

### Suppression checks

1. read_file: path is IN_CONTEXT (B02) -> suppress. Say it is in context at turn N.
2. read_file: CACHED_NOT_CHANGED (was read, compacted out) -> suppress with entity summary; ask for a specific entity if full text is needed.
3. search_text: graph can answer -> suppress and return the graph answer.
4. Convention lookup in memory -> suppress, return the convention.
5. File entities already loaded with the edit plan -> suppress, point to plan context.
6. Duplicate recent call -> handled by B34 dedup.

### Response

Inject a short block:

```
[TOOL SUPPRESSED: read_file]
Reason: file is already in context (turn 3).
Use instead: content above at [TOOL RESULT turn 3].
[/TOOL SUPPRESSED]
```

~30 tokens vs ~800 for a full read.

### Metrics

Record each suppression: tool, reason, tokens saved, turn. Summary line for the dashboard: "Suppressed N calls, ~X tokens saved."

## Impact (source estimate)

15–30% of tool-related tokens saved in typical sessions.
