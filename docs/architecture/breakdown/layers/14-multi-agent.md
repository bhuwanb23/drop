# Layer 14 — Multi-Agent Coordination

Image: [PNG](../images/layer-14-multi-agent.png) · [SVG](../images/layer-14-multi-agent.svg)

Purpose: use more than one agent only when it truly helps, and keep workers isolated and accountable.

```mermaid
flowchart TB
  A["Task"] --> G{"CMAA gate: parallel nodes? single agent struggled? no shared edits?"}
  G -->|no| SINGLE["Single agent (default)"]
  G -->|yes, all three| TDG["Build task graph + typed contracts"]
  TDG --> W1["Worker 1: own git worktree + own context"]
  TDG --> W2["Worker 2: own git worktree + own context"]
  W1 --> M["Merge train: conflict + contract + integration tests"]
  W2 --> M
  M --> V["VFEP 4-layer verification"]
  V --> TR["DTAMA: spans + handoff attribution"]
  TR -->|overhead over 15% or 2 hard conflicts| SINGLE
```

## Parts

| Part | Bottleneck | Job |
| --- | --- | --- |
| CMAA | B47 | Activation gate: three conditions must all hold; max 3 workers |
| CIA | B46 | Physical git worktrees, typed JSON contracts, commit-hash receipts, merge train |
| VFEP | B48 | 4-layer verification: pre-edit gates, coverage verifier, regression gate, risk review |
| DTAMA | B49 | Tracing spans, handoff records, failure attribution, overhead cap |

## Rules

- Single agent is default. Most tasks never pass the gate (source estimate: about 95% stay single-agent).
- No free-form chat between agents. Only typed contracts and commit hashes.
- Shared entity -> run in sequence. No shared entity -> may run in parallel.
- Conflict or overhead over 15% -> abort multi-agent and continue single.

## Details

`../../../solutions/09-multi-agent-coordination/shared-coordination-architecture.md`
