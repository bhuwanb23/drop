# Phase 12 — Business Logic Layer

Goal: the agent reasons correctly about constraints, dependencies, and scope. No over-engineering. API calls are checked against real signatures.

| Sub-phase | What gets built |
| --- | --- |
| 12.1 | CFPP (constraint-first planning): PLAN-A extract → PLAN-B check → PLAN-C annotated plan. Constraint Document is compaction-invariant. |
| 12.2 | DFPEP full link: dependency graph walk becomes the standard pre-edit check in EXECUTE |
| 12.3 | MVEP (minimal viable edit): complexity budget, abstraction gate (under 3 callers = not justified), match doc density |
| 12.4 | AEVL (API evidence check): graph lookup for internal APIs (0 tokens), targeted doc injection for external APIs (~200–500 tokens), typecheck after the edit |
| 12.5 | SPCP (skill-preserving collaboration): opt-in explain-first mode, debugging scaffold (show reasoning, not just the fix) |
| 12.6 | VLRA (verification load reduction): pre-checked diffs, risk levels (auto-approve, light review, full review) |

## Phase 12 gate

- The agent does not add an abstraction layer for a function with 2 callers.
- A call to a non-existent API endpoint is caught before code is written.
- Explain-first mode shows step-by-step reasoning next to the edit.

## Related files

- `../README.md` — plan overview.
- `../../architecture/breakdown/layers/09-business-logic.md` — business logic layer.
- `../../solutions/11-business-logic-domain/` — B54–B60.
