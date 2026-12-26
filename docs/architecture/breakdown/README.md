# Architecture Breakdown — Start Here

The full 75-bottleneck diagram is dense. This folder splits it into small parts: layers, phases, and flows. Every file has a Mermaid diagram so you can see one piece at a time. Design only, no code.

## How to read this folder

1. `00-big-picture.md` — the 15 layers in five bands and the task lifecycle.
2. `01-end-to-end-walkthrough.md` — one task followed from user input to commit.
3. `phases/01-orient.md` → `04-verify.md` — what happens in each of the four phases.
4. `layers/01-knowledge.md` → `15-user-experience.md` — one file per layer.
5. `flows/` — how edits, checks, and feedback move between layers.

## Visual diagrams

- Full diagram: `../rust-coding-agent-architecture.svg` (and `.png`).
- One image per layer: `images/README.md` (PNG + SVG for all 15 layers).
- Layer-to-bottleneck table: `../solution-layers.md`.

## Phase files

| Phase | File | Goal | Limits (source) |
| --- | --- | --- | --- |
| ORIENT | `phases/01-orient.md` | Understand the task and the code | 5 turns · 8K ctx · Tier-1 · read-only |
| PLAN | `phases/02-plan.md` | Build a validated edit plan | 3 turns · 12K ctx · Tier-2 · read-only |
| EXECUTE | `phases/03-execute.md` | Edit and test in a loop | 15 turns · 16K ctx · Tier-3 |
| VERIFY | `phases/04-verify.md` | Prove completion with evidence | 2 turns · 4K ctx · Tier-1 · read-only |

## Layer files

| # | Layer | File | Main IDs |
| --- | --- | --- | --- |
| 1 | Knowledge | `layers/01-knowledge.md` | B01–B03, B45, B55 |
| 2 | Session Intelligence Monitor | `layers/02-session-monitor.md` | B04, B09–B15 |
| 3 | Phased Harness | `layers/03-phased-harness.md` | B05–B08, B25–B27 |
| 4 | Context Sovereignty | `layers/04-context-sovereignty.md` | B41–B45 |
| 5 | Tool Reliability | `layers/05-tool-reliability.md` | B33–B36 |
| 6 | Safety Enforcement | `layers/06-safety-enforcement.md` | B37–B40 |
| 7 | Intent Alignment | `layers/07-intent-alignment.md` | B28–B32 |
| 8 | Cost Governance | `layers/08-cost-governance.md` | B50–B53 |
| 9 | Business Logic | `layers/09-business-logic.md` | B54–B60 |
| 10 | Edit Integrity | `layers/10-edit-integrity.md` | B61–B64 |
| 11 | Verification Integrity | `layers/11-verification-integrity.md` | B65–B67 |
| 12 | Environment & Process Control | `layers/12-environment-process.md` | B68–B72 |
| 13 | Domain Perception | `layers/13-domain-perception.md` | B73–B75 |
| 14 | Multi-Agent Coordination | `layers/14-multi-agent.md` | B46–B49 |
| 15 | User Experience | `layers/15-user-experience.md` | B16–B24 |

## Flow files

| Flow | File |
| --- | --- |
| Edit write path (write_file through all gates) | `flows/01-edit-write-flow.md` |
| Verification and completion gate | `flows/02-verification-gate.md` |
| Failure handling and stop conditions | `flows/03-failure-and-stop.md` |
| Data sharing and feedback loops | `flows/04-data-and-feedback.md` |

## Notes

- All percentages and numbers are source estimates. No measurements were made here.
- Detailed designs stay in `../../../solutions/` (one file per bottleneck).
- Problem records stay in `../../../bottlenecks/categories/`.
