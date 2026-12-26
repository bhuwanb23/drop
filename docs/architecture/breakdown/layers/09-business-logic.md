# Layer 9 — Business Logic Layer (DFL)

Image: [PNG](../images/layer-09-business-logic.png) · [SVG](../images/layer-09-business-logic.svg)

Purpose: make the agent respect project rules, dependencies, API truth, and code size limits.

```mermaid
flowchart LR
  A["Pre-ORIENT: constraints + API + domain facts"] --> B["Pre-CODE: dependency map + size budget"]
  B --> C["Pre-COMMIT: constraint + dependency check"]
  C --> D["Post-TASK: evidence package + risk route"]
```

## Parts

| Part | Bottleneck | Job |
| --- | --- | --- |
| CFPP | B54 | Extract constraints before planning; keep a Constraint Document |
| DFPEP | B55 | Dependency-first traversal before any entity edit |
| MVEP | B57 | Complexity and abstraction budget; keep changes minimal |
| AEVL | B58 | Verify APIs in graph or installed packages, not from memory |
| VLRA | B60 | Risk-stratified review: auto-approve, light review, full review |
| SPCP | B59 | Protect developer skills: explain choices, show diagnostics, teach the fix |
| Structural limit measures | B56 | Runtime bridges, spec files, and domain files for limits the model cannot know |

## Four checkpoints

1. Before reading code: constraints, API evidence, domain facts.
2. Before edits: dependency map and edit budget.
3. Before commit: constraint fit, dependency coverage, diff size.
4. After task: evidence package and review route.

## Rules

- Every changed entity gets a per-dependent answer (does it call, import, or test this?).
- New abstractions must have at least 3 callers or a stated reason.
- APIs not found in the graph or packages are blocked before write.

## Details

`../../../solutions/11-business-logic-domain/shared-domain-fidelity.md`
