# Phase 3 — EXECUTE

Goal: make edits and run tests in a tight loop until the plan is done and verified.

```mermaid
flowchart TB
  A["Turn start: SIM 7 checks"] --> B["Model call (Tier-3, scoped tools)"]
  B --> C["Tool request"]
  C --> D["TRL validation pipeline (S0-S7)"]
  D --> E["Safety gates: command tier, injection, SAST"]
  E -->|install new package| F["SCSG gate before install"]
  E --> G["Business logic checks: dependency, API, migration"]
  F --> G
  G --> H["Edit Integrity EIL stages 0-5 on write"]
  H --> I["Run checks: syntax, lint, tests, typecheck"]
  I --> J["VIS: test integrity, regression sort, sycophancy block"]
  J --> K{"Task done and tests pass?"}
  K -->|no| A
  K -->|yes| L["Go to VERIFY"]
  J -->|loop detected| M["Circuit breaker or plan re-anchor"]
  M --> A
```

## Limits (source)

- Max 15 turns, 16K context, Tier-3 quality model, edit and test tools.

## Each turn

1. **SIM checks** (before the model acts, under 100ms):
   - ① Checkpoint: freeze a correct solution; do not explore further.
   - ② Attribution: classify last failure (spec, capability, context, environment).
   - ③ Plan anchor: re-inject the ValidatedEditPlan if drift is seen.
   - ④ Loop check: exact, semantic, and oscillation.
   - ⑤ Pre-flight: syntax, lint, type before disk write.
   - ⑥ Completion: graduated verification, no naive early stop.
   - ⑦ Coverage + location: uncovered MUST EDIT items, navigation traps.
2. **Model call** with a stable cached prefix and phase-scoped tool schemas.
3. **Tool call** through TRL stages S0–S7 (resolve, schema, semantic, suppression, dedupe, permission, sandbox execute, result + acknowledgment).
4. **Safety**: command tiers (SCCAG), prompt injection trust tiers (DDCIP), inline SAST (ISGC).
5. **Domain checks**: dependency map (B55), API evidence (B58), migration safety (B72), concurrency and UI sensors when relevant (DPEL).
6. **Write**: EIL wraps every write. Stages: derived file check, freshness, fuzzy match, formatter, placeholder scan, post-edit reindex.
7. **Verify inline**: syntax + lint, targeted tests, typecheck, DOMAIN checks. BARD splits failures into new vs pre-existing. BARD and VIS block weakened tests.
8. **Loop control**: LBEA budget states, circuit breaker after 3 same errors, checkpoint every 3 turns.

## Special sensors

- UI change -> VVP (CSS check, then browser render, regression diff, accessibility).
- Concurrent code -> CSAS (static patterns, race detectors, stress test).
- New package -> SCSG (name, CVE, provenance, license, maintenance).
- Environment error -> ESCE classifies E/D/N/C; only C allows a code edit.

## Output

- Edits on disk (or branch / worktree).
- Test results, coverage, evidence hashes, trace spans.
- A checkpointed correct solution when tests first pass.

## Exit rules

- Done + checks pass -> VERIFY.
- Turn cap or budget exhausted -> report with evidence, do not claim done.
- Infeasible -> Impossibility Declaration.

## Details

`../../../solutions/04-harness-and-infrastructure/B25-phased-harness.md`
`../../../solutions/02-reasoning-and-intelligence/shared-control-plane.md`
`../../../solutions/12-edit-mechanics-quality/shared-edit-integrity.md`
