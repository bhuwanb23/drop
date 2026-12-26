# Category 1: Token and Cost Bottlenecks

Where agents burn money without value.

## B01 · Massive File Over-Reading — CRITICAL

- Agents read whole files when a signature or config key is enough.
- A 1,000-line file costs ~12,000 tokens; a 30-token snippet is enough.
- Reads take 76.1% of tokens. Execute 12.1%, edit 11.8%.
- Fix: never read a full file. Use AST-targeted extraction for the function, class, or import block.

## B02 · Repeated Re-Reading of Same Files — CRITICAL

- Multi-turn loops re-read files; nothing says "you already have this."
- Causes 3–10x token multiplication on long tasks.
- Retrieved code stays in context and builds up each round.
- Fix: read-cache manifest. Check before every read.

## B03 · Grep-and-Read Explosion — HIGH

- Grep → read-all workflow: ~95,000 tokens per query.
- Static embedding + BM25 fusion: ~1,900 tokens. 98% fewer, 99% quality.
- Fix: semantic + BM25 hybrid retrieval. About 50x cheaper.

## B04 · Termination Lag — CRITICAL (most underappreciated)

- 38–82% of successful runs solve the task on the first source edit.
- Agents keep going after the correct patch: median 35–37% (Qwen3-Coder), 54–60% (Laguna-XS.2) of steps.
- 1–8% of runs undo their correct patch.
- Median lag: 16 steps, or 35% normalized.
- Fix: confidence-based early stop. Run targeted tests after edit; stop when they pass.

## B05 · Prompt-Induced Waste — HIGH

- "Develop and compare several approaches" was the most wasteful instruction.
- Across six open-weight models it raised reasoning tokens 2.4–7.4x.
- Lean prompts: scores +10–15%, tokens −41–66%, API cost −33–67%.
- Fix: prompts that stop branching. Pick one approach and execute.

## B06 · Harness-Level Token Waste — CRITICAL

- The harness controls every part of the bill except model verbosity:
  - system prompt replay or cache
  - history replay or compaction
  - tool schema broadcast or scoping
  - retrieval payload size
  - retry triggers
- Writer Agent Harness, same six models: cost −41%, time −44%, tokens −38%, quality parity, quality/$ +82%, each model 33–61% cheaper.
- Tools limited to file + terminal: median physical tokens −77.9%, 12/12 quality passes.
- Fix: treat the harness as the main cost lever. Stable prefix for cache hits, incremental compaction, scoped tool schemas, failure-spend limits.

### B06 Expanded · Harness Failure Attribution — CRITICAL

- Failures come from three sources: model sees a case not in the instructions and infers an unsafe action; capability error (understands spec, cannot follow it); harness issues (bad token sampling, bad context handling).
- Greyling taxonomy, by harness function: Environment Contract, Operation Skills, Action Execution, Trajectory Regulation.
- The harness needs four separate failure-handling layers, not one generic retry.

## B07 · Context Accumulation Bloat — HIGH

- Reasoning traces, tool definitions, sub-agent prompts, long transcripts add up each turn.
- Harness and prompt assembly often matter more than model choice.
- At 80% of input budget, a cheap helper model folds history into a typed checkpoint. If the summary looks bad, compaction aborts.
- Fix: structured incremental compaction, done before overflow. Keep key decisions and code state.

## B08 · Language-Dependent Token Inflation — MEDIUM

- Token use varies by language; low-resource languages cost far more.
- Agents polish after tests pass and fight low-resource syntax instead of fixing the algorithm.
- Fix: detect target language early, adjust budgets, add examples for low-resource languages.
