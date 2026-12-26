# B53 · Unbounded Retry Cost — Solution

Severity: HIGH. Category: 10 Model routing and cost. Form: design only, no code.

## Problem

- Runaway budgets are a known production failure, not an edge case.
- Token Budgets paper: 63 confirmed incidents across 21 sub-projects and 18 ecosystems.
- Real losses: LangChain analyse/verify ping-pong $47,000 in 11 days. Codex 826-agent fan-out about $78,000 in 20 days (source estimates).
- Four shapes: retry storms, ReAct loops with a fuzzy done rule, multi-agent ping-pong, unbounded tool calls.
- Key point: the hard cap lives at the gateway. Key a token bucket on the root call ID. Every child call inherits that ID via parent_call_id from the SDK or harness.
- Budgets are infrastructure, not a prompt. The model cannot be told to stay in budget; the harness enforces it.

## Solution: Layered Budget Enforcement (LBEA)

### Layer 1: per-phase turn budget (B25)

ORIENT 5, PLAN 3, EXECUTE 15, VERIFY 2. The phase runner exits when the limit is reached, whatever the model says.

### Layer 2: per-session token budget

Set at start by task complexity:
- Simple (1–2 entities, 1 file): 15,000 tokens
- Moderate (3–5 entities, 2–3 files): 35,000
- Complex (5+ entities, 3+ files): 75,000
- Hard max: 150,000

Check before every model call: current tokens + estimated next call > budget -> stop and checkpoint. This stops the last call from overshooting.

### Layer 3: gateway cap (survives forks and retries)

- Root-scoped token bucket, keyed on root call ID, with parent_call_id on every child call.
- The LLM proxy rejects calls when the cap is hit. Agent code cannot bypass it.
- Multi-agent (B46–B49): workers share the root budget. If the root is empty, all workers stop. Prevents fan-out overspend.

### Four budget states

| State | Used | Behavior |
| --- | --- | --- |
| NOMINAL | <60% | normal |
| WARNING | 60–80% | no cascade escalation; no new graph queries outside scope; verification stays full |
| CRITICAL | 80–95% | finish current edit within 5 turns; no new plan steps; force checkpoint |
| EXHAUSTED | >95% | no new model calls; checkpoint; report from current evidence; tell user what is done, what is left, and a suggested next budget |

Rule: verification is never cut under pressure. Stop at 80% done with verified code, not 100% done with bad code.

### Retry budget (separate)

- Per error class: 2 retries (B34).
- Per phase: retries may use up to 20% of the phase token budget.
- Retry budget gone -> ask the user, do not jump to a stronger model. Retrying a bad approach is worse than asking.

### Circuit breaker

- 3 errors of the same type in a row (rate limit, timeout, format) -> open 30 seconds.
- 5 in a row -> open 5 minutes and notify user.
- 10 in a row -> hard stop, checkpoint, escalate.
- Read retry-after first. Else full-jitter backoff, 4–5 tries max. Keep retries near 10% of requests (Google SRE figure).

### Transparency (feeds B24 cost dashboard)

Show each state change: budget allocated, warning, critical, final use and efficiency versus single-frontier baseline. This builds trust and refines future estimates.

### Benchmarks

Linear call vs planning-heavy agent: about 70x spread; a bad run can go from 2,000 to 120,000 tokens. One source suggests a 40,000 per-run cap and an alert at 75%. Our levels (15K/35K/75K/150K) assume the 60–80% routing and cache savings, so each token buys 3–5x more work.

## Impact (source estimates)

Runaway cost becomes structurally impossible: the pre-call check and gateway bucket stop spending before the cap.
