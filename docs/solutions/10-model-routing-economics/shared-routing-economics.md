# Shared Model Routing and Economics Architecture for B50–B53

Design only, no code. One control system across the harness.

## Flow

1. **Phase routing (B50)**: decide once at phase entry, not per turn.
   - ORIENT -> Tier 1
   - PLAN -> Tier 2
   - EXECUTE -> complexity score (fanout + community crossing + edit type + bug history + coverage): LOW -> start Tier 1 cascade; MED -> start Tier 2; HIGH -> Tier 3 direct
   - VERIFY -> Tier 1
2. **Cache-preserving prefix (B51)**: Layer 0 identity, 1 phase rules, 2 tool schemas, 3 memory snapshot. Cache boundary before task text. Writes only at phase change (~3–4 per session). 70–85% prefix hit rate; 70–85% saved on prefix.
3. **Evidence-gated cascade (B52)**: for edits starting at Tier 1 or 2. Run -> pre-flight -> targeted tests. Pass -> done (about 60%). Fail -> inject failure evidence -> next tier (about 25%). Then Tier 3 (about 10%). Still fail -> user. Skip cascade when complexity is HIGH.
4. **Layered budget (B53)**:
   - Phase turn limits (5/3/15/2)
   - Session budget (15K/35K/75K, max 150K) with states NOMINAL -> WARNING 60% -> CRITICAL 80% -> EXHAUSTED 95%. Verification never cut. Cascade off at WARNING.
   - Retry budget: 2 per error class; 20% of phase budget. Circuit breaker 3 -> 30s, 5 -> 5min + notify, 10 -> stop.
   - Gateway token bucket on root call ID; children inherit parent_call_id; multi-agent workers share the root budget.
5. **Cost view (B24)**: per-turn tier, tokens, cache hit; per-phase routing, cascade stages, savings; per-session cost and ratio versus single frontier.

## Savings stack (source estimates)

- Routing B50: 40–60% vs single frontier
- Caching B51: extra 30–50% on prefix tokens
- Cascade B52: extra 20–40% within EXECUTE
- Budget caps B53: stop catastrophic overruns
- Combined target: 60–80% less cost. A $100 session aims for $15–25.

## Cross-category links

- Category 4: routing sits in the phase transition; budget check in the pre-turn pipeline; prefix built by the prompt builder.
- Category 8: compaction triggers earlier in WARNING; phase budgets (B44) match LBEA levels; PinnedBuffer is the cache-stable prefix.
- Category 7: gateway cap matches B37 authorization gate. Both live below the model and cannot be bypassed.
- Category 9: gateway bucket is the budget coordination for workers; root budget shared.
- Category 2: cascade failure injection feeds failure attribution (B09). Layer 2 = try stronger model; Layer 1 = fix spec first.

## Impact (source estimates)

| Bottleneck | Mechanism | Estimate |
| --- | --- | --- |
| B50 | Phase tiers + rule-based complexity | 40–60% less cost |
| B51 | Phase-level routing + stable prefix | both levers; 80–90% vs naive |
| B52 | Verify then escalate + inject evidence | frontier quality at ~1/5 cost on cascadeable edits |
| B53 | Three layers + circuit breaker + states | no runaway cost |

Numbers are source estimates, not measured.
