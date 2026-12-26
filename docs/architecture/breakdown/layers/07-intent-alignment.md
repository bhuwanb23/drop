# Layer 7 — Intent Alignment Layer (IAL)

Image: [PNG](../images/layer-07-intent-alignment.png) · [SVG](../images/layer-07-intent-alignment.svg)

Purpose: keep the agent inside the user's request and agree on what "done" means.

```mermaid
flowchart LR
  U["User task"] --> R["RBAA: request boundary + entity scope"]
  R --> H["HCR: rule priority user > project > config"]
  H --> G{"GIAD: ambiguous?"}
  G -->|yes| Q["One focused question with choices"]
  G -->|no| P["IAPAV: pin instruction"]
  P --> D["DDE: definition of done"]
  D --> OUT["Scoped task for harness"]
```

## Parts

| Part | Bottleneck | Job |
| --- | --- | --- |
| RBAA | B28 | Allow only primary + dependency entities; block self-chosen extra work |
| HCR + ConstraintRegistry | B29 | Rule priority and automatic escalation on repeated violations |
| GIAD | B32 | Detect ambiguity from the graph; ask one question with concrete choices |
| IAPAV | B30 | Pin the instruction so it survives compaction |
| DDE | B31 | Completion gate; needs CompletionEvidence before "done" |

## Rules

- A model default never overrides an explicit user rule.
- A question must be singular, specific, and give choices.
- "Done" is a checked state, not a sentence from the model.

## Details

`../../../solutions/05-developer-agent-misalignment/shared-intent-alignment.md`
