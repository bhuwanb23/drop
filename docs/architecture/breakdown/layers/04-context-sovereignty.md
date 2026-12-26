# Layer 4 — Context Sovereignty Layer (CSL)

Image: [PNG](../images/layer-04-context-sovereignty.png) · [SVG](../images/layer-04-context-sovereignty.svg)

Purpose: keep the context window small, typed, and safe from loss during compaction.

```mermaid
flowchart TB
  A["Session start: frozen memory snapshot"] --> B["Typed slots: system, pinned, plan, entities, history, tools, working"]
  B --> C{"Usage threshold"}
  C -->|50%| W["Warn + optional trim"]
  C -->|80% or drift| COMP["Structured compaction: deterministic gist"]
  COMP --> B
  P["PinnedBuffer: rules + plan + scope"] --> B
  S["Scratchpad: full detail on disk, 15-token ref"] --> B
  B --> OUT["Context sent to model"]
```

## Parts

| Part | Bottleneck | Job |
| --- | --- | --- |
| ContextBudgetManager | B41, B44 | Fixed token slots; sweet spot 8K–32K tokens (source estimate) |
| Structured compaction | B42 | Trigger at 50% warn and 80% mandatory; deterministic gist, no model call |
| PinnedBuffer | B30, B42 | About 47 tokens of rules, scope, and plan re-injected after each compaction |
| ESSODR scratchpad | B43 | Long reasoning traces on disk; context keeps a small reference |
| GAPMS | B45 | Cross-session project memory with git anchor |

## CompactionInvariant set

These items are never compacted: TaskPlan, PinnedConstraints, scope boundary (RBAA), safety rules, Constraint Document, pre-edit test baseline, Impossibility Declaration, user override log.

## Rules

- Never drop scope, rules, or the plan to save space.
- Compaction is deterministic so the result is the same every run.
- State drift above 0.7 forces compaction early.

## Details

`../../../solutions/08-context-window-engineering/shared-context-sovereignty.md`
