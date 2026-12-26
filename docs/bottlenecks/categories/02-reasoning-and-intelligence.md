# Category 2: Reasoning and Intelligence Bottlenecks

Where the agent thinks wrong, too much, or too little.

## B09 · Coherence Collapse — CRITICAL

- Edit quality is the top failure mode (60–70%) on SWE-bench for capable models.
- Coherence Collapse: the agent reaches correct code, then overwrites or thrashes it.
- Dominant pattern: 39.7% on SWE-bench, 32.3% on PolyBench.
- A near-correct-corrupted sub-type is not caused by context-window loss.
- Fix: patch checkpointing. Snapshot after every good edit+test cycle. Roll back on failure.

### B09 Expanded · Harness vs Model Attribution — CRITICAL

- MAST taxonomy: 14 failure modes in 3 groups — Specification Issues 41.77%, Inter-Agent Misalignment 36.94%, Task Verification 21.30%. Based on 200+ traces across 7 multi-agent frameworks.
- 41.77% are specification issues: the agent got wrong or incomplete instructions. These are harness bugs, not model bugs.

## B10 · Strategic Misalignment — HIGH

- Three failure types: strategic misalignment, local-optima stagnation, execution errors.
- The agent knows the task but takes the wrong strategy: symptom fix or workaround.
- Fix: short plan before edits, mapping task to files and functions. Check the plan against the codebase first.

## B11 · Failure to Locate Correct Code — HIGH

- Agent knows the goal but never opens the right file or function.
- Fix: repo intelligence (knowledge graph, LSP go-to-definition, symbol search), not grep luck.

## B12 · Infinite Loops / Stuck Behavior — HIGH

- Repeats the same attempt, oscillates between choices, or reads files endlessly.
- Repeated actions like edit (4x) and scroll_down (4x) cascade.
- Fix: track action patterns. Same sequence 3+ times with no progress → force a strategy change or escalate.

## B13 · Cascading Edit Failures — HIGH

- 1,185 of 2,294 task instances (51.7%) have 1+ failed edits.
- Cascading failed edits cause another 23.4% of failures.
- Fix: lint/parse-check every edit before applying. Reject and regenerate bad edits.

## B14 · Excessive Post-Solution Verification — MEDIUM-HIGH

- Agents spend extra steps verifying and exploring.
- Median termination lag: 16 steps, 35% normalized.
- Fix: run the test for the change. If it passes, run the full suite once. No extra file exploration.

## B15 · Incomplete Multi-File Understanding — HIGH

- Incomplete file coverage: 11–15%.
- Incomplete multi-file work: 4–7%.
- No holistic awareness.
- Fix: dependency map before edits. Use the graph to find callers, tests, and configs for changed functions.
