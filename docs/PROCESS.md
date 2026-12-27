# How Research Content Is Stored

New content arrives one response at a time. Use this process for every response.

## Rules

1. Do not put a whole response in one file. Split it by topic.
2. Each category has one file in `bottlenecks/categories/`.
3. Each bottleneck has its own section inside its category file: ID, name, severity, what happens, evidence, fix.
4. Update `bottlenecks/README.md` (index) when an ID is added.
5. Update `bottlenecks/complete-register-v3.md` when severity or counts change.
6. Keep the original text in `research/` as the source record. Category files are the working reference.
7. Add new architecture or priority plans to `architecture/`.
8. If new content adds a new category, create the next numbered file and add it to the index.
9. No ID may be reused with a new meaning. If a source uses a clashing ID, map it in `bottlenecks/id-mapping.md` first.
10. No check or build is needed for docs. Verify the file list after writing.

## Folder map

```
docs/
├── README.md                   start page
├── PROCESS.md                  this file
├── principles/                 research rules
├── research/                   source records (as received)
├── bottlenecks/
│   ├── README.md               index of all IDs and categories
│   ├── id-mapping.md           ID conflicts
│   ├── complete-register-v3.md register of 60 bottlenecks
│   └── categories/
│       ├── 01-token-and-cost.md
│       ├── 02-reasoning-and-intelligence.md
│       ├── 03-user-experience.md
│       ├── 04-harness-and-infrastructure.md
│       ├── 05-developer-agent-misalignment.md
│       ├── 06-tool-use-failures.md
│       ├── 07-safety-and-operations.md
│       ├── 08-context-window-engineering.md
│       ├── 09-multi-agent-coordination.md
│       ├── 10-model-routing-economics.md
│       └── 11-business-logic-domain.md
├── solutions/                  design solutions, one file per bottleneck
│   ├── 01-token-and-cost/      B01–B08 + shared architecture
│   ├── 02-reasoning-and-intelligence/  B09–B15 + control plane
│   ├── 03-user-experience/     B16–B24 + integration map
│   ├── 04-harness-and-infrastructure/  B25–B27 + unified harness
│   ├── 05-developer-agent-misalignment/  B28–B32 + intent alignment
│   ├── 06-tool-use-failures/   B33–B36 + tool reliability layer
│   ├── 07-safety-and-operations/  B37–B40 + safety enforcement layer
│   ├── 08-context-window-engineering/  B41–B45 + context sovereignty layer (Rust)
│   ├── 09-multi-agent-coordination/  B46–B49 + coordination architecture (design only)
│   ├── 10-model-routing-economics/  B50–B53 + routing and budget architecture (design only)
│   ├── 11-business-logic-domain/  B54–B60 + domain fidelity layer (design only)
│   ├── 12-edit-mechanics-quality/  B61–B64 + edit integrity layer (design only)
│   ├── 13-verification-integrity/  B65–B67 + verification integrity system (design only)
│   ├── 14-environment-process/  B68–B72 + environment and process control (design only)
│   └── 15-domain-specific-blind-spots/  B73–B75 + domain perception layer (design only)
├── architecture/               attack plans, layered design
├── analysis/                   AI vs user needs, vision maps
├── investigations/             JCode, OpenCode
├── plan/                       implementation plan: README + phases/00–17 + subphases/
├── spec/                       pre-implementation spec (prompts, tools, TDG, PEVG, gists, config, build order, tests, release checks)
├── technologies/              candidate tech, resolved Rust + Ollama stack, model tiers
├── workstreams/
├── decisions/
├── templates/
└── notes/
```
