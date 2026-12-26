# Phase 4 — VERIFY

Goal: prove the task is complete with evidence, not with model confidence.

```mermaid
flowchart TB
  A["VERIFY start"] --> B["L1 Syntax + lint (under 300ms)"]
  B --> C["L2 Existing tests targeted (BARD classifies failures)"]
  C --> D["L2.5 Business verification (constraints, business rules)"]
  D --> E["L3 Typecheck (modified files)"]
  E --> F["L3.5 Domain checks: VVP for UI, CSAS for concurrency"]
  F --> G["L4 Test generation for uncovered entities + mutation sanity"]
  G --> H["L5 Full suite once"]
  H --> I["ERCP: build CompletionEvidence package"]
  I --> J{"DDE completion gate"}
  J -->|all MUST_RESOLVE closed| K["Done: report + proof"]
  J -->|gap or failure| L["Back to EXECUTE with the gap named"]
  M["TETIS: tests not weakened"] --> J
  N["EOSB: no unproven override"] --> J
```

## Limits (source)

- Max 2 turns, 4K context, Tier-1 model, read-only tools.

## Steps

1. **L1** syntax + lint on every changed file.
2. **L2** run tests that cover the changed entities. BARD labels each failure: NEW_FAILURE, PRE_EXISTING, NEWLY_FLAKY, KNOWN_FLAKY.
3. **L2.5** check business constraints and data-layer rules (DFL pre-commit).
4. **L3** incremental typecheck on modified files.
5. **L3.5** visual pipeline for UI changes, concurrency analysis for concurrent code (DPEL).
6. **L4** require tests for uncovered changed entities. A one-mutation sanity test must fail.
7. **L5** run the full suite once at task completion. Multi-agent tasks also run cross-subtask integration tests.
8. **VIS**:
   - TETIS compares tests against the pre-task baseline. A weakened test is a BLOCKER.
   - BARD keeps pre-existing failures out of the fix loop.
   - EOSB requires a re-run when the model claims a pass without evidence or bows to pressure.
9. **Build CompletionEvidence**: diff, test results, coverage, mutation score, VIS findings, domain reports, trace links.
10. **DDE gate**: completion passes only when all MUST_RESOLVE items are closed.

## Blockers (cannot complete)

- Weakened test or surviving mutant.
- Unresolved new failure.
- Accessibility violation from VVP.
- Confirmed data race or deadlock from CSAS.
- BLOCKER placeholder from EIL (DPS).
- Unsupported completion claim (EOSB / ERCP).

## Output

- Completed task with a proof package.
- Or a specific gap list sent back to EXECUTE.

## Details

`../../../solutions/09-multi-agent-coordination/B48-verification-stack.md`
`../../../solutions/13-verification-integrity/shared-verification-integrity.md`
`../../../solutions/03-user-experience/B17-evidence-completion.md`
