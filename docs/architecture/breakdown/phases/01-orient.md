# Phase 1 — ORIENT

Goal: understand the task and the code before any plan or edit.

```mermaid
flowchart LR
  A["TaskPlan request"] --> B["Intent Alignment: scope + rules"]
  B --> C["FPIDS feasibility check"]
  C -->|infeasible| H["Impossibility Declaration + halt"]
  C -->|ok| D["Knowledge search: graph + FTS5 + semantic"]
  D --> E["Find entities, tests, conventions"]
  E --> F["Capture test baseline + schema graph"]
  F --> G["Output: TaskPlan"]
```

## Limits (source)

- Max 5 turns, 8K context, Tier-1 model, read-only tools.

## Steps

1. Load the task, pinned constraints, and scope from Intent Alignment (B28–B32).
2. Run the feasibility pre-check: permissions, dependency dry-run, circular deps, resources (B70).
3. Initialize the schema graph if the task touches the database (B72).
4. Capture the test baseline and flaky registry before any edit (B66).
5. Search with the Knowledge Layer: AST index, FTS5 BM25, semantic search (B01–B03).
6. Use DFPEP to list dependency entities (B55).
7. Run the domain checks that apply before reading code (B54, B56, B58).
8. Write the TaskPlan.

## Output

- TaskPlan: goal, entity list, test list, constraints, open questions.
- Pre-task baselines: test results, flaky list, AST fingerprints.

## Exit rules

- Feasible -> go to PLAN (skip if simple).
- Infeasible -> Impossibility Declaration and stop.
- Ambiguous -> one focused question via GIAD, then continue.

## Layers used

Intent Alignment, Knowledge, Business Logic, Environment & Process, Verification Integrity (baseline).

## Details

`../../../solutions/04-harness-and-infrastructure/B25-phased-harness.md`
`../../../solutions/14-environment-process/B70-feasibility-gate.md`
