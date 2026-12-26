# B11 · Failure to Locate Correct Code — Solution

Severity: HIGH. Category: 2 Reasoning and intelligence.

## Problem

- Agent knows the goal but searches with grep intuition, not structure.
- Costs ~95,000 tokens on the wrong path (see B03) and wastes turns before real work.

## Solution: Multi-Strategy Symbol Resolution Pipeline (MSRP)

Reuse the B01 retrieval engine for navigation. Finding code is a graph traversal problem, not a search problem.

## Cascade

1. Extract symbols from the task description (<50ms, 0 tokens). Example: "fix the validateToken null check" -> ["validateToken", "null", "auth"].
2. Graph exact match (<1ms). Confidence >0.9 -> return with context.
3. Graph fuzzy match within the inferred community (<10ms). Confidence >0.7 -> return with callers and tests.
4. BM25 + semantic hybrid (<60ms). Confidence >0.5 -> return.
5. LSP go-to-definition on demand (<200ms).
6. Ask the model to pick from candidates. Last resort, costs tokens.

## Navigation Trap detection

- Weak models often loop between shell (ls/cd) and read_file with no edit between. This "Navigation Loop" means it cannot build a repo map.
- If detected: force a graph lookup, then inject the target file and entity, and say "go directly there, do not browse."
