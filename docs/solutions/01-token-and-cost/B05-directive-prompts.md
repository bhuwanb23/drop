# B05 · Prompt-Induced Waste — Solution

Severity: HIGH. Category: 1 Token and cost.

## Problem

- "Develop and compare several approaches" raises reasoning tokens 2.4–7.4x.
- Lean prompts: scores +10–15%, tokens −41–66%.

## Solution: Directive system prompts with anti-pattern blockers

### Layer 1: System prompt (cached, stable)

```
You are a coding agent. For every task:
1. Identify the exact change needed
2. Locate the exact code to change
3. Make the change
4. Verify it works

Rules:
- Pick ONE approach and execute it. Do not compare approaches.
- Do not explain what you will do. Do it.
- Do not restate the request. Act.
- After editing, run the relevant test. Report pass/fail.
- If tests pass, stop. Do not refactor further.
```

### Layer 2: Task prompt (minimal)

- Task description
- Graph-retrieved context (max 8K tokens)
- Files changed this session
- Specific test command or check

### Layer 3: Anti-pattern blockers

Never: compare approaches, make method tables, explain trade-offs unasked, rewrite verified code, re-read a file from the last 3 turns.

## Prompt token budget (source values)

| Part | Budget |
| --- | --- |
| System prompt | 500–800 (cached) |
| Task context | 2,000–8,000 |
| History | 2,000–4,000 (compacted) |
| Tool results | 1,000–3,000 (truncated) |
| Total active | 5,500–15,800 |

Targets the 8K–32K sweet spot.
