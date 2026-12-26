# Layer 11 — Verification Integrity System (VIS)

Image: [PNG](../images/layer-11-verification-integrity.png) · [SVG](../images/layer-11-verification-integrity.svg)

Purpose: make tests trustworthy. Stop weakened tests, sort real regressions from old failures, and block unproven claims.

```mermaid
flowchart TB
  A["Before task: test baseline + flaky registry"] --> B["During edit: compare tests to baseline"]
  B -->|test weakened| BLK["WEAKENING: BLOCK"]
  B -->|test same| OK1["NEUTRAL: allow"]
  B -->|test stronger| OK2["STRENGTHENING: allow + log"]
  C["Test run fails"] --> D["BARD: classify failure"]
  D --> E["NEW_FAILURE -> fix"]
  D --> F["PRE_EXISTING -> ignore"]
  D --> G["NEWLY_FLAKY -> 3-run protocol"]
  H["Model claims pass without proof or bows to pressure"] --> I["EOSB: require re-run with evidence"]
```

## Parts

| Part | Bottleneck | Job |
| --- | --- | --- |
| TETIS | B65 | Baseline of test strength; diff classify WEAKENING / NEUTRAL / STRENGTHENING; protect CI files; mutation sanity |
| BARD | B66 | Run tests before edits; classify failures by baseline and flaky registry |
| EOSB | B67 | Detect false verification claims, dismissed errors, confidence pressure; require re-run |

## Rules

- Existing test baseline is ground truth; code-only guessing about flakiness is not allowed.
- Weakening, surviving mutant, or unresolved new failure is MUST_RESOLVE for DDE.
- No pass is accepted from words alone; a test result or tool trace is needed.
- For concurrent code, one mutation removes a lock; tests must catch it (link to CSAS).

## Details

`../../../solutions/13-verification-integrity/shared-verification-integrity.md`
