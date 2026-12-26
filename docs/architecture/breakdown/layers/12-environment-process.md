# Layer 12 — Environment & Process Control (EPCA)

Image: [PNG](../images/layer-12-environment-process.png) · [SVG](../images/layer-12-environment-process.svg)

Purpose: separate environment, dependency, and network failures from code failures; run commands safely; enforce git and database rules.

```mermaid
flowchart TB
  E["Error"] --> C["ESCE: classify E / D / N / C"]
  C -->|E, D, N| ENV["No code edit; report environment fix"]
  C -->|C| CODE["Edit allowed"]

  R["Command"] --> P["PECL: classify ATOMIC / BUILD / INTERACTIVE / BACKGROUND"]
  P --> T["Injected non-interactive flags; tiered timeouts; process registry"]

  T["Task"] --> F["FPIDS: permission, deps, cycle, resource, API checks"]
  F -->|fail| IMP["Impossibility Declaration + halt"]

  G["Git action"] --> GD["GDES: atomic commit, message, branch, protected hunks, PR size"]

  DB["Schema change"] --> S["SAMI: schema graph, migration graph, 5 safety checks"]
```

## Parts

| Part | Bottleneck | Job |
| --- | --- | --- |
| ESCE | B68 | Classify error source: environment, dependency, network, code |
| PECL | B69 | Process classes, non-interactive flags, build timeouts, background registry |
| FPIDS | B70 | Pre-task feasibility checks and honest stop |
| GDES | B71 | Git rules: atomic commits, message shape, protected work, PR size warning |
| SAMI | B72 | DB schema graph, migration order and reversibility, data-safety checks |

## Rules

- Only code-class errors authorize a code edit.
- No command runs in interactive mode; background processes are cleaned at session end.
- Infeasible tasks stop at once, before spending budget.
- Agent never stages user hunks. PR over 500 lines gets a warning (source rule).

## Details

`../../../solutions/14-environment-process/shared-environment-process.md`
