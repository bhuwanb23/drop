# Complete Bottleneck Map of AI Coding Agents

Source: agent response, stored as-is. Covers AI-side, user-side, harness-side, and infrastructure-side. Evidence-backed.

Note: IDs B01–B27 in this document are a new scheme. They differ from the earlier register in `bottlenecks/bottleneck-register.md` (B01–B20). See `bottlenecks/id-mapping.md`.

## Why this matters

Goal: an agent fast like JCode, harnessed like DeepSeek, intelligent like Claude Code, easy to adapt like OpenCode. Start from every thing that goes wrong, then remove each one.

## Category 1: Token and cost bottlenecks

### B01 · Massive File Over-Reading — CRITICAL

- Agents read full files when a signature or config key is enough.
- A 1,000-line file costs ~12,000 tokens to read, when a 30-token snippet is enough.
- Read operations take 76.1% of total tokens. Execute is 12.1% and edit is 11.8%.
- Fix: never read a full file. Use AST-targeted extraction: pull the function, class, or import block.

### B02 · Repeated Re-Reading of Same Files — CRITICAL

- Multi-turn loops re-read files because nothing says "you already have this."
- Causes 3–10x token multiplication on longer tasks.
- Earlier retrieved code stays in context and builds up across rounds.
- Fix: keep a read-cache manifest. Check "do I already have this?" before every read.

### B03 · Grep-and-Read Explosion — HIGH

- Naive grep → read workflow: ~95,000 tokens per query.
- Static embedding + BM25 fusion: ~1,900 tokens.
- That is 98% fewer tokens with 99% retrieval quality.
- Fix: use semantic search + BM25 hybrid retrieval. About 50x cheaper at nearly the same quality.

### B04 · Termination Lag — CRITICAL (most underappreciated)

- 38–82% of successful runs get a correct solution on the first source edit.
- Agents keep spending steps after the correct patch.
- Post-solution steps: median 35–37% for Qwen3-Coder, 54–60% for Laguna-XS.2.
- In 1–8% of cases, extra work undoes the correct patch.
- Median termination lag: 16 steps. Median normalized lag: 35%.
- Fix: confidence-based early stopping. Edit, run targeted tests, stop when they pass.

### B05 · Prompt-Induced Waste — HIGH

- Instruction to "develop and compare several approaches" was the most wasteful.
- Across six open-weight models, it raised reasoning tokens 2.4–7.4x.
- Lean system prompts raised scores 10–15%, cut tokens 41–66%, and cut API cost 33–67%.
- Fix: write prompts that prevent branching. Pick one approach and execute it.

### B06 · Harness-Level Token Waste — CRITICAL

- The harness controls every part of the bill except model verbosity:
  - system prompt replay or caching
  - history replay or compaction
  - tool schema broadcast or scoping
  - retrieval payload size
  - retry triggers
- With six fixed models and only the harness swapped (Writer Agent Harness):
  - cost per task −41%
  - wall-clock time −44%
  - tokens −38%
  - quality at parity
  - quality per dollar +82%
  - every model 33–61% cheaper
- Limiting tools to file + terminal cut median physical tokens 77.9% with 12/12 quality passes.
- Fix: the harness is a bigger cost lever than the model. Use stable prefixes for cache hits, incremental compaction, scoped tool schemas, and failure-spend limits.

### B07 · Context Accumulation Bloat — HIGH

- Reasoning traces, tool definitions, sub-agent prompts, and long transcripts add up each turn.
- Harness and prompt assembly often matter more than model choice.
- At 80% of input budget, a cheaper helper model folds history into a typed checkpoint. If the summary looks bad, compaction aborts.
- Fix: structured incremental compaction. Compress old history before overflow, keeping key decisions and code state.

### B08 · Language-Dependent Token Inflation — MEDIUM

- Token use varies by language. Low-resource languages cost far more.
- Agents polish after tests pass and fight low-resource syntax instead of fixing the algorithm.
- Fix: detect target language early and adjust budgets and strategy. Add language examples for low-resource languages.

## Category 2: Reasoning and intelligence bottlenecks

### B09 · Coherence Collapse — CRITICAL

- On SWE-bench, edit quality is the top failure mode (60–70%) for capable models.
- Coherence Collapse: the agent reaches correct code, then overwrites or thrashes it.
- Dominant SWE-Agent pattern: 39.7% on SWE-bench, 32.3% on PolyBench.
- A near-correct-corrupted sub-type is not caused by context-window loss.
- Fix: patch checkpointing. Snapshot after every good edit+test cycle. Roll back on failure.

### B10 · Strategic Misalignment — HIGH

- Three failure types: strategic misalignment, local-optima stagnation, execution errors.
- The agent knows the task but takes the wrong strategy: symptom fix or workaround.
- Fix: short plan before edits, mapping the task to files and functions. Check the plan against the codebase first.

### B11 · Failure to Locate Correct Code — HIGH

- Agent knows the goal but never opens the right file or function.
- Fix: use repo intelligence (knowledge graph, LSP go-to-definition, symbol search), not grep luck.

### B12 · Infinite Loops / Stuck Behavior — HIGH

- Repeating the same attempt, oscillating between choices, or endless file reads.
- Repeated actions like edit (4x) and scroll_down (4x) cascade.
- Fix: track action patterns. If the same sequence repeats 3+ times with no progress, force a strategy change or escalate.

### B13 · Cascading Edit Failures — HIGH

- 1,185 of 2,294 task instances (51.7%) have 1+ failed edits.
- Cascading failed edits cause another 23.4% of failures.
- Fix: lint/parse-check every edit before applying. Reject and regenerate bad edits.

### B14 · Excessive Post-Solution Verification — MEDIUM-HIGH

- Agents spend extra steps verifying and exploring.
- Median termination lag: 16 steps. Median normalized lag: 35%.
- Fix: run the specific test for the change. If it passes, run the full suite once. No extra file exploration.

### B15 · Incomplete Multi-File Understanding — HIGH

- Incomplete file coverage: 11–15%.
- Incomplete multi-file work: 4–7%.
- Zero holistic awareness.
- Fix: build a dependency map before edits. Use the graph to find callers, tests, and configs for changed functions.

## Category 3: User experience bottlenecks

### B16 · "Almost Right" Solutions — CRITICAL (66% of developers)

- Top frustrations: almost-right answers (66%), debugging AI code takes longer than writing it (45%).
- Fix: show uncertainty. Say when guessing. Ask the user when multiple approaches exist.

### B17 · Confident Hallucination Without Evidence — CRITICAL

- Agent says "done, tests pass" without running tests, or runs the wrong command.
- Guessing looks like progress; asking looks like failure.
- Fix: never claim "done" without proof. Report what changed, what test ran, and the output. Ask when unsure.

### B18 · Additive-Only Coding — HIGH

- Agents add code instead of changing or deleting it. They rarely delete.
- Dead code builds up. Old code stays. Comments are removed. Unclear code gets changed.
- Fix: search for existing code before adding. Prefer edits over duplicates. Check for dead code after the task.

### B19 · Small Changes Breaking Everything — HIGH

- Small tweaks break unrelated features.
- Overconfident refactoring rewrites working code and breaks hidden edge cases.
- Fix: tight edit scope and diff awareness. No "while I'm here" edits.

### B20 · Session Memory Loss — HIGH

- Chat paradigm forces long prompts and loses intent when the session ends.
- Users repeat old bugs and repeat corrections.
- Fix: persistent project memory: conventions, past bugs and fixes, preferences, architecture decisions. Load relevant memories at session start.

### B21 · Developer Exhaustion and Attention Fragmentation — HIGH

- Long prompt writing, lost intent, and confusion at high complexity.
- Babysitting an agent can be more tiring than writing the code.
- Fix: cut required attention. Short status updates. No needless questions. Act when clear; ask one focused question when ambiguous.

### B22 · Complexity Ceiling — CRITICAL

- Beyond a codebase size, the agent confuses itself. The chat-with-agent model does not scale.
- Sonnet 4 has context overflow as its top failure mode (35.6%).
- Fix: split complex tasks into scoped subtasks. Each uses focused context. Coordinate via a light planner.

### B23 · Security and Dangerous Actions — HIGH (emerging)

- 2025: bad code (SQL concatenation, hardcoded keys).
- 2026: the agent runs as a process with credentials on a real machine. Example: backup in wrong folder, then `rm -rf` on the drive.
- Fix: sandbox destructive actions. Require approval for deletion, DB changes, system commands, dependency changes. Preview destructive diffs.

### B24 · Token Cost Complaints Growing — HIGH (accelerating)

- Excessive token complaints for Codex: 8.1% → 19.1% (Aug–Oct 2025 vs May–Jul 2026). +11.0 points.
- Largest growth of any complaint category. This supports the project thesis.

## Category 4: Harness and infrastructure bottlenecks

### B25 · Harness Design as Hidden Variable — CRITICAL

- The harness affects token use, tool call overhead, and reasoning efficiency.
- Harness code changes faster than model retraining. A harness update can change tools, context handling, or loop termination with the same model.
- The orchestration layer sets the token bill: how many tokens a task uses and the price per token.

### B26 · Multi-Agent Coordination Loss — MEDIUM-HIGH

- Orchestrator summarizes; worker loses detail.

### B27 · Early Stopping Is Harder Than It Looks — MEDIUM

- At the 75k cap, uninterrupted continuation has higher solve rates at lower mean token cost than both restart policies.
- Early stopping needs attempt-level discrimination and net compute savings vs. continuation. "Detect failure, restart" is worse than continuing.

## How the map fits the vision

| Goal | Bottlenecks to solve | Key mechanism |
| --- | --- | --- |
| Fast like JCode | B01, B02, B03, B04, B14 | AST-targeted reads, read cache, early stop |
| Harnessed like DeepSeek | B06, B07, B25 | Prefix caching, incremental compaction, scoped tools, failure limits |
| Intelligent like Claude Code | B09, B10, B11, B15 | Patch checkpointing, pre-edit plan, graph navigation |
| Easy to adapt like OpenCode | B22, B25 | Modular architecture, API-first design, pluggable models |
| Reduces tokens | B01–B08, B14 | Context engineering layer |
| Helps in everything, not static | B16, B17, B20, B21 | Persistent memory, uncertainty signals, evidence-based completion |
| Makes AI work faster | B04, B05, B12, B27 | Lean prompts, loop detection, smart stopping (not naive restart) |
| Completes work with fewer tokens | ALL | Systemic: bottlenecks compound |

## Compound effect

- Current agent, typical task: 100,000 tokens.
  - 76% reads, 12% exec, 12% edits
  - +35% wasted after solution (termination lag)
  - +38% harness overhead
  - +3–10x re-reading multiplication
  - Useful work: ~8–15% of tokens
- After solving B01+B02+B04+B06: ~12,000–20,000 tokens. Useful work: ~60–80%.
- Solving the top 4 bottlenecks may give 5–8x token reduction with equal or better task success.

## Recommended first targets

1. B06 (Harness design) — foundation for everything.
2. B01+B02+B03 (Read efficiency) — largest token category (76%).
3. B04 (Termination lag) — 35–60% free savings with smart stopping.
4. B09 (Coherence collapse) — patch checkpointing blocks the top failure mode.
5. B20 (Persistent memory) — makes the agent dynamic, not static.
