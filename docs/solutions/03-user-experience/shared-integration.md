# Shared Integration for Category 3 (B16–B24)

Developer experience layer over the Category 1–2 infrastructure.

## Layout

- Output layer: B16 confidence disclosure, B17 evidence completion, B21 minimal interaction, B24 token dashboard -> one Completion Report.
- Middleware layer (pre-action validation): B18 additive check, B19 scope enforcement, B22 task decomposition, B23 permission tiers + sandbox.
- Base: B20 project memory (SQLite), loaded each session.

## Cross-category principle

Most Category 3 parts are user-facing surfaces of earlier systems:

| Part | Reuses |
| --- | --- |
| B16 confidence | B04 PEVG signals |
| B17 evidence chain | tool execution layer, B09 checkpoints, B15 tests |
| B19 scope | B10 plan + B15 impact map |
| B22 decomposer | B01 community detection |
| B24 dashboard | B01–B08 metrics |

## Combined impact estimate (source values)

| Bottleneck | Key metric | Estimate |
| --- | --- | --- |
| B16 | "Almost right" | Review effort halved |
| B17 | False completion | Removed by design |
| B18 | Codebase bloat | Duplicates blocked; dead code flagged |
| B19 | Unexpected breakage | "While I'm here" edits blocked |
| B20 | Re-explanation | 500–2000 tokens per session saved; 2–3 fewer rounds |
| B21 | Developer fatigue | 50%+ less attention per task |
| B22 | Complexity ceiling | ~5 to ~50 files |
| B23 | Destructive accidents | Preview + double confirm |
| B24 | Cost complaints | Visible savings, spending controls |

Categories 1–3 together: cheap (8–12x token cut), correct (main failure modes blocked), and trustworthy (evidence, memory, safety). The source says the effect is multiplicative, not additive.

All numbers here are source estimates, not measured results.
