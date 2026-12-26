# Category 10: Model Routing and Cost Economics

The economics gap.

## B50 · Single-Model-For-Everything Waste — CRITICAL

- Route planning, exploration, implementation, and review to different models.
- One reported workflow went from ~$100 to $15–20 per run.
- Opus 5 end to end: ~$100 per attempt.
- Routing gives 40–60% cost cut vs. one frontier model.
- A good cascade sends ~90% of queries to small models with no quality loss, and reserves frontier models for 8–12%.
- Fix: route by task complexity. Do not run one top model for all steps.

## B51 · Routing + Caching Compound — HIGH

- Routing alone: 40–60% savings.
- Routing + prompt caching: 60–80% total savings (common in production).
- Fix: combine routing and caching.

## B52 · Cascade Model Architecture (FrugalGPT Pattern) — HIGH

- FrugalGPT: route queries through models of rising capability. Up to 80% cost cut with the same accuracy as the strongest model alone.
- Scrouting: a small repo-scouting model routes repo-level tasks. Best single-model solve rate on its SWE-bench Pro Python test at about 1/5 the cost per solve.
- Fix: try cheap models first; escalate only on failure or low confidence.

## B53 · Unbounded Retry Cost — HIGH

- An agent retrying a debug task 30 times at top-tier prices is a slow budget emergency.
- Token Budgets work: 63 documented production LLM-agent failures — token overrun, runaway loops, budget exhaustion, unbounded retry.
- Fix: hard cap of 15–25 iterations per agent task. Add a token cap.
