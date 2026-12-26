# Layer 3 — Phased Harness Architecture (PHA)

Image: [PNG](../images/layer-03-phased-harness.png) · [SVG](../images/layer-03-phased-harness.svg)

Purpose: run the task in four bounded phases instead of one open-ended chat.

```mermaid
flowchart LR
  O["ORIENT: read-only, 5 turns, 8K"] --> P["PLAN: read-only, 3 turns, 12K"]
  P --> E["EXECUTE: edit + test, 15 turns, 16K"]
  E --> V["VERIFY: read-only, 2 turns, 4K"]
  V -->|fail| E
  V -->|pass| DONE["CompletionEvidence"]
  subgraph TURN["Every turn"]
    A["SIM checks"] --> B["Model call (tier by phase)"]
    B --> C["Scoped tools + gates"]
    C --> D["Post-turn: update state"]
  end
```

## Four phases

| Phase | Turns | Context | Model | Tools | Output |
| --- | --- | --- | --- | --- | --- |
| ORIENT | 5 | 8K | Tier-1 | Read-only | TaskPlan |
| PLAN | 3 | 12K | Tier-2 | Read-only | ValidatedEditPlan |
| EXECUTE | 15 | 16K | Tier-3 | Edit, test | Edits + checkpoints |
| VERIFY | 2 | 4K | Tier-1 | Read-only | CompletionEvidence |

## Per-turn pipeline

1. SIM checks (checkpoint, attribution, plan, location, loop, progress, budget).
2. Model call with cached prefix, phase context, and only the tools allowed in this phase.
3. Tool call through TRL, safety, scope, pre-flight, sandbox, evidence capture, cache and graph update.
4. Post-turn: compact at 80%, checkpoint interval, confidence update, termination check, metrics.

## Supporting parts

- Typed contracts (B26): structured input/output between phases and workers.
- Adaptive termination (B27): progress tracking and stop signals.
- Scoped tool schemas (B25): fewer tools per phase, stable prefix cache.

## Rules

- A phase cannot exceed its turn, context, or tool limits.
- The prefix stays stable inside a phase so prompt cache hits.
- Simple tasks may skip PLAN. Complex tasks may use multi-agent after the activation gate.

## Details

`../../../solutions/04-harness-and-infrastructure/shared-unified-harness.md`
`../../../solutions/04-harness-and-infrastructure/B25-phased-harness.md`
