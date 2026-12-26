# Category 8: Context Window Engineering

Deep mechanics of context management.

## B41 · Context Window Entropy — CRITICAL

- 84% of multi-step agent tasks fail past 15 consecutive loops.
- Agents start strong, lose coherence as context fills, and fail like reasoning errors but from context management.
- Two effects: attention dilution from chatter, and state drift (the agent's task model diverges from reality).
- Fix: track context use. Compact at 50%; mandatory compaction at 80%. Never fill the window naturally.

## B42 · Compaction-Induced Amnesia — HIGH

- Mid-task, the agent summarizes its own context, then rebuilds details from a summary of a summary.
- What the agent saves may not match what it later needs. Saving more uses more of the small window.
- Fix: structured compaction, not free-form summary. Keep: task state (structured), active files (list), pending changes (diff), constraints (list). Drop: intermediate reasoning, old tool outputs, resolved discussion.

## B43 · Reasoning Traces Consuming Execution Budget — HIGH

- The window fills with the agent's own reasoning, leaving no room to execute.
- The agent must hold the whole plan in active context while writing code.
- Fix: externalize reasoning to scratchpad files. Main context: task, relevant code, current diff. Scratchpad: plan, alternatives, reasons. Read only when needed.

## B44 · Optimal Context Size Violation — MEDIUM-HIGH

- Big windows (200K, 128K) do not mean better results. Long context dilutes focus, adds latency, costs more.
- Sweet spot: 8K–32K tokens for most coding tasks.
- Fix: target 8K–32K active tokens. Budget context like constrained memory: allocate, track, free.

## B45 · No Cross-Session Memory — HIGH

- "Continue where we left off" gives confused output because the agent remembers no earlier session.
- Fix: external persistent project knowledge base (SQLite, JSON). Store file purposes, naming rules, test patterns, architecture decisions, prior bug fixes. Load relevant entries at session start.
