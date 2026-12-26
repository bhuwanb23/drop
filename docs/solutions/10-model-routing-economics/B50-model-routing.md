# B50 · Single-Model-For-Everything Waste — Solution

Severity: CRITICAL. Category: 10 Model routing and cost. Form: design only, no code.

## Problem

- One frontier model for every step is the most costly mistake today.
- An agentic task runs 50K–500K tokens: 3–15 steps of 5K–20K, times a 2–5x retry factor. Goldman Sachs 2026: about 24x more tokens than a chat exchange (source estimates).
- No single model wins on every coding task. The best model depends on the task type, not on a general rank.
- Cost data: FrugalGPT matches a flagship at up to 98% lower cost. Hybrid LLM router: 40% fewer large-model calls. AutoMix: >50% lower compute. swe-router: $75.09 vs $251.04 for always-Opus across 24 models and 21 tasks, 70.1% cheaper for 6.4% less quality (94% of quality at under a third of the price). ACRouter: 49.98% for $13.21 vs always-Opus 43.83% for $34.02.
- Warning: learned routers collapse on new task types. On out-of-distribution agentic coding tasks, light classifiers scored 8.93–21.43%, below random at 31.25%. The router must adapt, not just classify.

## Solution: Phase-Anchored Model Routing (PAMR)

### Principle: route by harness phase, not by the request text

The harness already has phases (B25). Each has different model needs. Route for cost: pick the cheapest model that is adequate for the phase, not the "best" model.

| Phase | Work | Tier |
| --- | --- | --- |
| ORIENT | Search, graph queries, file reads. High volume, simple, verifiable | Tier 1 |
| PLAN | Decomposition, entity checks, impact map. Needs structure; plan quality steers all later work | Tier 2 |
| EXECUTE | Code edits. Highest stakes. Depends on edit complexity | Mixed: Tier 1 simple, Tier 2 moderate, Tier 3 hard |
| VERIFY | Test result synthesis, completion evidence. Mostly deterministic tools and structured output | Tier 1 |

### Within-EXECUTE complexity routing (deterministic rules, no trained classifier)

Signals come from systems already built:
- Entity fanout (PEIM B15): many callers -> more complex -> higher tier.
- Community crossing (graph, B01): edit crosses Louvain communities -> Tier 3.
- Edit type (scope, B28): rename or format -> Tier 1; logic change -> Tier 2; interface change -> Tier 3.
- Bug history (Project Memory B45): entity caused bugs before -> higher tier.
- Test coverage (B48): uncovered entity with complex logic -> higher tier.

A rule engine over structural properties does not collapse on new task types the way a learned classifier does.

### Model tiers (abstract, so vendors can change)

- Tier 1 fast/cheap: Haiku-class, Qwen-small-class, Flash-class. ORIENT all, VERIFY all, simple EXECUTE edits.
- Tier 2 balanced: Sonnet-class. PLAN all, moderate EXECUTE edits.
- Tier 3 frontier: Opus-class. Only complex EXECUTE edits, about 8–12% of turns.

### The 90/10 rule

Send about 90% of calls to small or mid models, keep 8–12% for frontier.
- ORIENT 100% Tier 1
- PLAN 100% Tier 2
- EXECUTE ~70% Tier 2, ~20% Tier 1, ~10% Tier 3
- VERIFY 100% Tier 1

## Impact (source estimates)

Route for cost, not for accuracy; no learned router beat always picking the strongest model on accuracy. Rule-based routing is more robust to new tasks. Target 40–60% savings versus one frontier model, with no quality loss on the 85–90% of steps where the cheaper model is enough.
