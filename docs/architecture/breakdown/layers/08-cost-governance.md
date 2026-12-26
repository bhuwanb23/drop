# Layer 8 — Cost Governance Layer (CGL)

Image: [PNG](../images/layer-08-cost-governance.png) · [SVG](../images/layer-08-cost-governance.svg)

Purpose: pick the cheapest model that can do the current phase, and stop runaway spend.

```mermaid
flowchart LR
  P["Phase entry"] --> R["PAMR: pick model tier by phase + complexity"]
  R --> C["CPRA: hold the model for the whole phase (keep cache)"]
  C --> X["Execute"]
  X --> F{"Failed with clear evidence?"}
  F -->|no| ACC["Accept"]
  F -->|yes| E["EGCE: escalate one tier with evidence"]
  E --> X
  X --> B["LBEA: budget state per step, phase, task"]
  B -->|critical| STOP["Circuit breaker or halt"]
```

## Parts

| Part | Bottleneck | Job |
| --- | --- | --- |
| PAMR | B50 | Model tier by phase: ORIENT Tier-1, PLAN Tier-2, EXECUTE Tier-3 by complexity, VERIFY Tier-1 |
| CPRA | B51 | Route at phase entry only; never switch models per request |
| EGCE | B52 | Verify then escalate one tier, only on failure with evidence |
| LBEA | B53 | 5-level budgets: step, phase, task, session; states NOMINAL -> WARN -> CRITICAL -> EXHAUSTED |

## Rules

- Model choice is fixed for a phase to protect the prompt cache.
- Cascade skips high-complexity steps and never escalates twice for the same step.
- Circuit breaker: 3 same errors -> 30s cool down (source design).

## Details

`../../../solutions/10-model-routing-economics/shared-routing-economics.md`
