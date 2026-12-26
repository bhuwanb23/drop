# B44 · Optimal Context Size Violation — Solution

Severity: MEDIUM-HIGH. Category: 8 Context window engineering. Language: Rust.

## Problem

- Large windows exist, but filling them hurts.
- One compaction on a 125K window costs $0.40, about 21 cached follow-up turns (source estimate).
- The working range for coding tasks is 8K–32K active tokens. Above that: diluted attention, higher latency, higher cost, low-value padding.

## Solution: Active Context Allocator (ACA)

### Graduated entity loading (enforced by budget)

Always load at the smallest tier. Escalate only when needed.

| Tier | Content | Size (source estimate) |
| --- | --- | --- |
| 1 Signature | One-line signature | 5–20 tokens |
| 2 Entity body | Full function/struct | 50–300 tokens |
| 3 Full file | Whole file | 200–2000 tokens |

Tier by reason:
- Location check, impact map planning, caller update -> signature only.
- Pre-edit load, test coverage, explicit body request -> entity body.
- Explicit file request -> full file.
- If budget is full: try evicting entities first; else fall back to signature.

### Hard phase budgets (target 70–80% use; leave room for the reply)

| Phase | Total | Reserved for reply | Context |
| --- | --- | --- | --- |
| Orient | 8,000 | 2,000 | 6,000 (system 700, pinned 100, plan 500, scratch ref 15, signatures 3,000, tools 1,685) |
| Execute | 16,000 | 6,000 | 10,000 (system 700, pinned 100, plan 300, scratch ref 15, bodies 4,000, diff 1,000, tools 3,885) |
| Verify | 4,000 | 1,500 | 2,500 (system 700, pinned 100, plan 300, diff 800, tools 600) |

Plan phase uses 12K by default (B41).

## Impact (source estimates)

Active context stays in the 8K–16K range. No dilution from a 200K window. Latency and cost track task complexity.
