# Phase 2 — PLAN

Goal: turn the TaskPlan into a validated edit plan before any file changes.

```mermaid
flowchart LR
  A["TaskPlan"] --> B["CFPP: extract project constraints"]
  B --> C["DFPEP: dependency map"]
  C --> D["MVEP: edit size and abstraction budget"]
  D --> E["AEVL: verify every API against graph or docs"]
  E --> F["Build dependency graph + task graph (TDG)"]
  F --> G["Validate plan: files, order, tests, risks"]
  G -->|cannot proceed| H["Impossibility Declaration or ask user"]
  G -->|ok| I["Output: ValidatedEditPlan"]
```

## Limits (source)

- Max 3 turns, 12K context, Tier-2 model, read-only tools.

## Steps

1. CFPP: collect constraints from user, project conventions, and code comments. Save the Constraint Document as a CompactionInvariant.
2. DFPEP: map direct, transitive, shared, build, and test dependents of every target entity.
3. MVEP: set a complexity budget and check that new abstractions have enough callers.
4. AEVL: confirm each API exists in the project graph or installed packages. No API from memory.
5. Build the edit plan: file order, edit type, tests, rollback points.
6. Plan-level verification: check scope, constraint fit, and coverage of MUST EDIT items.
7. Produce the ValidatedEditPlan, which SIM will anchor to during EXECUTE.

## Output

- ValidatedEditPlan: ordered edits, entity list, constraint checklist, test plan, risks.
- Constraint Document (never compacted).

## Exit rules

- Plan valid -> go to EXECUTE.
- Plan impossible -> halt with evidence.
- Plan ambiguous -> ask one focused question.

## Layers used

Business Logic, Knowledge, Intent Alignment, Context Sovereignty (plan pin).

## Details

`../../../solutions/11-business-logic-domain/B54-constraint-preflight.md`
`../../../solutions/11-business-logic-domain/B55-dependency-mandate.md`
`../../../solutions/11-business-logic-domain/B57-minimal-change.md`
