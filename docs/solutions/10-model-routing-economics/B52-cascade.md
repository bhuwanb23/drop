# B52 · Cascade Model Architecture — Solution

Severity: HIGH. Category: 10 Model routing and cost. Form: design only, no code.

## Problem

- Routing (B50) decides before the call. A cascade decides after seeing the output.
- Routing picks a model; cascading tries a pool of models in order until the answer is good. Cascade routing can skip or reorder models step by step. Quality estimation is the hard part.
- Why cascades work for coding: solve sets are nested. Tasks a weak model solves are mostly a subset of what the strongest solves. Set overlap: 0.941, 0.912, 0.773 across three SWE-bench benchmarks (source estimates).
- If the cheap model succeeds, the expensive one adds nothing. Only the cheap model's failures need a stronger model.

## Solution: Evidence-Gated Cascade Escalation (EGCE)

### Principle: escalate on proof of failure, not on a guess

1. Run the cheap model.
2. Check the result with the existing verification stack (PEVG B04, pre-flight B13).
3. Pass -> accept at cheap cost.
4. Fail -> escalate one tier.

The quality gate is deterministic. No extra quality-estimator model call. The question is "did the edit pass syntax, lint, typecheck, and targeted tests?", not "does the model feel unsure?".

### Cascade for EXECUTE edits

- Stage 1 Tier 1: run edit -> pre-flight (syntax, lint, SAST, typecheck) -> targeted tests. Pass -> done. Fail -> Stage 2 with the failure record.
- Stage 2 Tier 2: inject Stage 1 failure record -> run edit -> checks and tests. Pass -> done. Fail -> Stage 3 with both records.
- Stage 3 Tier 3: inject Stage 1+2 records -> run edit -> verify. Still fail -> capability limit, escalate to user.

Expected split (source estimates): 60% stop at Tier 1, 25% at Tier 2, 10% at Tier 3, 5% worst case at Tier 3.

### Skip the cascade when complexity is already clear

Go direct to Tier 2 or Tier 3:
- interface change with more than 10 callers
- cross-community refactor
- entity with high prior bug count

Trying Stage 1 there just wastes a turn.

### Cache cost

A failed Stage 1 causes a model switch and may break the cache. Cascade pays off when Stage 1 success (about 80–90% on simple edits) beats the cache cost of failures. Good for simple to moderate edits; not for complex ones.

### Failure evidence injection

Send the stronger model:
- the failed diff exactly
- the exact failure: test name, lint rule, or syntax error
- the weaker model's reasoning (from scratchpad, B43)

This turns escalation into stepwise refinement. The stronger model does not repeat the failed approach. Standard FrugalGPT just retries; this gives more information.

### Classify the failure before escalating

Use B09 failure attribution: a Layer 2 failure (capability) means try a stronger model. A Layer 1 failure (bad spec) means fix the spec first; no tier will solve it.

## Impact (source estimates)

FrugalGPT matched GPT-4 at one-fifth the cost, and in one case added about 1.5 points at 80% lower cost. This version reuses the verification stack as judge and injects failure evidence, so escalation is cheaper and smarter.
