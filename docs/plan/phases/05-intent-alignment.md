# Phase 5 — Intent Alignment Layer (IAL)

Goal: the agent stays in scope, follows constraints, never completes without evidence, and asks one question when ambiguity blocks it.

| Sub-phase | What gets built |
| --- | --- |
| 5.1 | RBAA (request boundary authorizer): allowed entity scope from the TDG. All out-of-scope edits blocked. |
| 5.2 | HCR (constraint registry): three priority levels (user explicit > project > config). Raises level on repeat violations. |
| 5.3 | GIAD (graph-informed ambiguity detector): find ambiguity before the task starts. Ask one focused question with clear choices. |
| 5.4 | IAPAV (instruction anchor): take the instruction from the user message, check it after every EXECUTE edit |
| 5.5 | DDE (definition-of-done engine): four-part gate: ENTITY_EDITED + CALLER_UPDATED + TESTS_PASS + LINT_PASS |
| 5.6 | PinnedBuffer hardening: check constraint injection after compaction, detect violations |

## Phase 5 gate

- The agent cannot edit out-of-scope entities.
- `task_complete` is rejected without all four DDE criteria.
- Ambiguity comes out as one question before ORIENT starts.

## Related files

- `../README.md` — plan overview.
- `../../architecture/breakdown/layers/07-intent-alignment.md` — IAL design.
- `../../solutions/05-developer-agent-misalignment/` — B28–B32.
