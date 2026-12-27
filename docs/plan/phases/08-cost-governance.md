# Phase 8 — Cost Governance Layer (CGL)

Goal: every model call uses the right model for its complexity. The budget is enforced. Token spend cannot run away.

| Sub-phase | What gets built |
| --- | --- |
| 8.1 | PAMR (phase-anchored model routing): pick the model at phase entry, keep it for the whole phase, log the choice |
| 8.2 | EGCE (evidence-gated cascade): Tier-1 → check → Tier-2 → check → Tier-3. At most one step up per step. |
| 8.3 | LBEA (5-level budget): track tokens per step, phase, task, session, and gateway |
| 8.4 | Budget states: NOMINAL → WARNING → CRITICAL → EXHAUSTED. Each state changes behavior. |
| 8.5 | Circuit breaker: 3, 5, or 10 same-type errors trigger 30 s, 5 min, or hard-stop cooldowns |
| 8.6 | FPIDS runtime link: count impossibility signals. The threshold drops at WARNING budget. |

## Phase 8 gate

- The agent uses Tier-1 for ORIENT and VERIFY.
- Complex EXECUTE steps move to Tier-3 with evidence.
- The budget hard stop fires before EXHAUSTED.
- The circuit breaker trips on repeated same-type errors.

## Related files

- `../README.md` — plan overview.
- `../../spec/config.md` — `[budget]` fields.
- `../../architecture/breakdown/layers/08-cost-governance.md` — CGL design.
