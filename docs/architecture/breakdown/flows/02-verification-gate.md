# Flow 2 — Verification and Completion Gate

How evidence is built, checked, and accepted.

```mermaid
flowchart TB
  A["Edit applied"] --> B["L1 Syntax + lint (under 300ms)"]
  B --> C["L2 Targeted tests covering changed entities"]
  C --> D["BARD: new failure vs pre-existing vs flaky"]
  D --> E["L2.5 Business rules (constraints, data layer)"]
  E --> F["L3 Typecheck (modified files)"]
  F --> G["L3.5 VVP for UI, CSAS for concurrency"]
  G --> H["L4 Tests for uncovered entities + mutation check"]
  H --> I["L5 Full suite once at completion"]
  I --> J["TETIS + EOSB findings"]
  J --> K["ERCP: CompletionEvidence package"]
  K --> L{"DDE gate"}
  L -->|all MUST_RESOLVE closed| OK["Task complete with proof"]
  L -->|any open item| BACK["Back to EXECUTE with named gap"]
  S["SCSG package audit"] --> K
```

## Layers and what they prove

| Layer | Question | Layer source |
| --- | --- | --- |
| L1 | Does it parse and lint? | EIL + SIM pre-flight |
| L2 | Do tests that cover the code pass? | VFEP + BARD |
| L2.5 | Do project constraints and business rules hold? | Business Logic + F15 |
| L3 | Does the type system accept it? | VFEP |
| L3.5 | Is the UI usable and accessible? Is the concurrency safe? | DPEL |
| L4 | Is there a test for each uncovered entity, and can it fail? | VFEP + TETIS mutation |
| L5 | Does the whole suite pass? | VFEP |
| Evidence | Are tests unchanged or stronger? Any unproven claim? | TETIS, EOSB, ERCP |

## DDE blockers (completion stops)

- Test weakened, or a mutant survives.
- New failure not fixed.
- Placeholder or stub from EIL Stage 4.
- Accessibility violation from VVP.
- Confirmed data race, deadlock, or unsynchronized shared state from CSAS.
- Critical supply chain block from SCSG.
- Missing or weak evidence claim from EOSB / ERCP.

## Related solution files

- Verification integrity: `../../../solutions/13-verification-integrity/shared-verification-integrity.md`
- VFEP: `../../../solutions/09-multi-agent-coordination/B48-verification-stack.md`
- Completion evidence: `../../../solutions/03-user-experience/B17-evidence-completion.md`
- Domain perception: `../../../solutions/15-domain-specific-blind-spots/shared-domain-perception.md`
