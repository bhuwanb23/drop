# B25 · Harness Design as Hidden Variable — Solution

Severity: CRITICAL. Category: 4 Harness and infrastructure.

## Problem

- The harness sets tools, context size, stop rules, error reporting, caching, and resend policy.
- Same model + different harness = very different cost, latency, and success.
- Most harness designs grow by accident and are never audited. Each choice has a token cost that compounds.
- Writer Agent study: six models fixed, only the orchestration layer changed -> −41% cost, −44% wall time, −38% tokens, quality parity, +82% quality per dollar.

## Solution: Phased Harness Architecture (PHA)

The harness is a pipeline of phases, not one loop. Each phase has its own budget, tools, model tier, and exit rule.

### Phases

| Phase | Purpose | Tools allowed | Blocked | Budget | Max turns | Model | Output | Exit |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| ORIENT | Understand task, find code | graph_query, search, read_file, memory_load | write, execute, commit | 8K | 5 | fast | TaskPlan | plan validated or max turns |
| PLAN | Validate plan on graph, order edits | graph_query, read_file | write, execute, commit | 12K | 3 | fast | ValidatedEditPlan | passes graph check or escalate; skip for SIMPLE |
| EXECUTE | Apply edits + verify | write_file, execute, lint, typecheck, run_tests | search, graph_query | 16K | 15 | quality | EditResult + test evidence | PEVG >= 0.85 or max turns |
| VERIFY | Full suite + report | run_tests, lint, typecheck, git_diff | write_file | 4K | 2 | fast | CompletionEvidence (B17) | evidence complete |

Checkpoint every 3 turns in EXECUTE.

### Why phase separation matters

- Tool scoping: 20+ tools = 2,000–4,000 tokens per turn; phase tools = 200–400. Over 15 turns: 27,000–54,000 tokens saved.
- Safety by blocking: ORIENT cannot edit; EXECUTE cannot wander in search; VERIFY cannot edit.
- Model routing: ORIENT, PLAN, VERIFY use the cheap model; EXECUTE uses the quality model. Quality model runs ~40% of turns, not 100%.

### Phase transition

```
run_harness(task, session):
  plan = run_phase(ORIENT, {...})
  edit_plan = plan.as_edit_plan() if plan.complexity == SIMPLE
              else run_phase(PLAN, {...})
  edit_result = run_phase(EXECUTE, {edit_plan, entity_bodies, scope_boundary})
  evidence = run_phase(VERIFY, {edit_result, expected_tests})
  return CompletionReport(evidence)
```

### Phase runner

Each turn:
1. Run SIM pre-turn checks (<100ms). Stop or inject if needed.
2. Call the phase's model with scoped tool schemas.
3. For each tool call: permission check (B23), approval if needed, execute via evidence layer (B17), inject result.
4. If context > 80% of budget -> compact (B07).
5. Checkpoint at interval (B09).
6. If exit condition met -> return phase output.
7. On max turns -> escalate as PhaseTimeout; do not retry.

### Stable prefix caching

System prompt layers:
- Layer 0: identity + core rules (~200 tokens, never changes)
- Layer 1: phase instructions (~150, per phase)
- Layer 2: tool schemas (~200–400, per phase)
- Layer 3: project memory (~500–800, per session)

Layers 0–2 stay byte-identical within a phase. Dynamic content goes in the user message. Source math: 15 turns x 800 = 12,000 tokens uncached vs 1,920 cached = 84% saved.

### Metrics pipeline

Track per phase and per turn: turns used vs budget, tokens in/out/cached, tokens saved by scoping, model tier, wall time, tool calls and errors, exit reason, SIM actions, context fill, progress delta. Session total: tokens, cost, unoptimized estimate, savings %, phases done/skipped. This feeds the B24 dashboard.

## Integration

This is the runtime that hosts Categories 1–3. Each system maps to a layer:

- B01–B03 graph/search: ORIENT and PLAN tools
- B02 cache: tool layer
- B04 PEVG: EXECUTE exit
- B05 prompts: system prompt
- B06: scoped schemas + prefix cache
- B07: per-phase budgets
- B09: EXECUTE checkpoints
- B10: PLAN output -> EXECUTE input
- B12: SIM pre-turn
- B13, B17, B19, B23: tool execution layer
- B14, B16: VERIFY
- B20: system prompt layer 3
- B21: question gate in phase runner
- B22: pre-ORIENT decomposition
- B24: metrics pipeline

## Impact (source estimates)

- 70–80% fewer schema tokens per turn.
- 84% fewer system prompt tokens over a session.
- ~60% of turns on the cheap model.
- No accidental edits during ORIENT or VERIFY.
- Every token attributed to a phase and purpose.
