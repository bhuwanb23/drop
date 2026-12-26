# Layer 5 — Tool Reliability Layer (TRL)

Image: [PNG](../images/layer-05-tool-reliability.png) · [SVG](../images/layer-05-tool-reliability.svg)

Purpose: validate every tool call before it runs and check that the model uses the result.

```mermaid
flowchart LR
  C["Tool call"] --> S0["S0 Resolve: name, alias, phase scope"]
  S0 --> S1["S1 Schema: params, types, enums"]
  S1 --> S2["S2 Semantic: file, entity, command"]
  S2 --> S3["S3 Suppress: already in context?"]
  S3 --> S4["S4 Dedupe: same call cached?"]
  S4 --> S5["S5 Permission: phase, tier, approval"]
  S5 --> S6["S6 Execute in sandbox + evidence hash"]
  S6 --> S7["S7 Inject result + track acknowledgment"]
  S7 --> OUT["Result or clear error"]
```

## Stages

| Stage | Job | Bottleneck |
| --- | --- | --- |
| S0 Resolve | Registry lookup, alias redirect, phase scope check | B33 |
| S1 Schema | Required params, types, enum values | B34 |
| S2 Semantic | File exists, entity exists, command is safe | B34 |
| S3 Suppression | Skip data already in context or cache | B36 |
| S4 Dedupe | Return cached result for an identical call | B36 |
| S5 Permission | Phase scope, tier auth, user approval | B34 |
| S6 Execute | Run in sandbox, hash the evidence | B35 |
| S7 Result | Inject result; detect ignored, skipped, or made-up results | B35 |

## Rules

- A tool call never reaches the system before S0–S5 pass.
- Errors tell the model what to fix, not only that it failed.
- Every execution gets an evidence hash for the action trace.

## Details

`../../../solutions/06-tool-use-failures/shared-tool-reliability.md`
