# Coding Agent Research

Research notes: an efficiency-first coding agent.

## Start here

- `PROCESS.md` — how new content is stored (split by category, fixed rules)
- `bottlenecks/README.md` — index of all 75 bottlenecks
- `architecture/attack-plan.md` — Phase 1/2/3 plan
- `architecture/solution-layers.md` — all 15 solution layers mapped to B01–B75
- `architecture/breakdown/` — start at `breakdown/README.md`: one file per layer, one per phase, four flow diagrams
- `architecture/rust-coding-agent-architecture.svg` / `.png` — full single-page diagram
- `spec/README.md` — pre-implementation spec: prompts, tools, data shapes, config, build order, tests
- `plan/README.md` — implementation plan: 17 phases with sub-phases, gates, and milestones
- `technologies/rust-ollama-stack.md` — resolved Rust + Ollama stack
- `technologies/ollama-model-tiers.md` — hardware-aware model table

## Folders

| Folder | Contents |
| --- | --- |
| `bottlenecks/categories/` | 15 category files, one per group (B01–B75) |
| `bottlenecks/` | Index, ID mapping, register v3 |
| `solutions/` | Solution designs, one file per bottleneck (all B01–B75) |
| `architecture/` | Attack plan and system design |
| `research/` | Source records: efficiency synthesis, first map, references |
| `analysis/` | AI vs user needs, vision-to-bottleneck map |
| `investigations/` | JCode questions, OpenCode notes |
| `technologies/` | Candidate technologies, resolved Rust + Ollama stack, model tiers |
| `spec/` | Pre-implementation spec: prompts, tools, TDG, PEVG, gists, completion evidence, integration, config, build order, tests, release checks |
| `plan/` | Implementation plan overview and one file per phase (0–17) with sub-phases and gates |
| `workstreams/` | Research workstreams R1–R6 |
| `decisions/` | Decision register D01–D11 (D03–D11 closed in response 21) |
| `principles/` | Research rules |
| `templates/` | Record format for findings |
| `notes/` | Raw ideas and user vision |

## Current state

- Active bottleneck scheme: v2, 75 bottlenecks, 15 categories.
- Old v1 register (B01–B20) is history only. See `bottlenecks/id-mapping.md`.
- All findings are hypotheses. Evidence needs checking before design.
