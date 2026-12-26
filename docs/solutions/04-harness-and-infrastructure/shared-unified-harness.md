# Shared Harness Architecture for B25–B27

Category 4 is the execution substrate for all earlier solutions.

## Entry

User task -> complexity classifier (B22):
- SIMPLE / MODERATE -> single-agent Phased Harness (B25)
- COMPLEX+ -> decompose, then Typed Contract Coordination (B26). Multi-agent only when needed.

## Phased harness (B25)

ORIENT (fast, ~8K) -> PLAN (fast, ~12K, skip if simple) -> EXECUTE (quality, ~16K) -> VERIFY (fast, ~4K).
Each phase: scoped tools, hard context budget, turn limit, exit rule, model tier.

## Per-turn pipeline

1. Pre-turn SIM checks: checkpoint (B09), attribution (B09 Expanded), plan anchor (B10), location (B11), loop (B12), progress (B27), budget (B24). Inline, <100ms, 0 tokens.
2. Model call: cached prefix + phase context + turn content, scoped schemas, routed model tier.
3. Tool layer: schema validation (B34), permission (B23), scope (B19), pre-flight (B13), duplicate (B18), sandbox run, evidence capture (B17), cache update (B02), graph reindex (B01).
4. Post-turn: compact at 80% (B07), checkpoint interval (B09), PEVG update (B04), termination check (B27), metrics emit (B25).

## Infrastructure

- SQLite knowledge store: entities, edges, FTS5, vectors, cache, memory, metrics, sessions.
- Graph: Tree-sitter + Louvain, cross-file resolution.
- Sandbox: FS and network isolation, tiered permissions.
- Git: checkpoints, diffs, rollbacks, freeze protocol.

## Combined impact (source estimates)

| Bottleneck | Mechanism | Estimate |
| --- | --- | --- |
| B25 | Phase separation, scoped tools, prefix caching, model routing | −41% cost, −44% wall time, +82% quality per dollar |
| B26 | Typed contracts, minimal orchestrator | No summary loss; overhead <15% |
| B27 | Progress tracking, PEVG stop, checkpoint rollback | Termination lag 35–60% -> <5% |

## Design fit

This category delivers the "harnessed" part of the goal: fast like JCode, harnessed like DeepSeek, intelligent like Claude Code, easy to adapt like OpenCode.
