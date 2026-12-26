# B51 · Routing + Caching Compound — Solution

Severity: HIGH. Category: 10 Model routing and cost. Form: design only, no code.

## Problem

- Routing and caching multiply, they do not add. Together: common reports of 60–80% cost cut with no quality loss.
- Most teams do only one. Caching cuts repeated prefix cost about 70%. Routing moves 60% of calls to small models. Both together: 80–90% versus a naive setup (source estimates).
- Conflict: per-turn model routing saves only about 1% because every model switch writes a new cache. Switching models on every turn breaks the cache each time.
- Data: "Don't Break the Cache" (Jan 2026) found caching cut API cost 41–80% and time to first token 13–31% across OpenAI, Anthropic, Google.

## Solution: Cache-Preserving Routing (CPRA)

### Principle: keep the cache stable. Decide at phase level, not turn level

- Choose the model tier once, at phase entry. Keep it for the whole phase.
- Simpler: no routing cost each turn.
- Better: prefix cache stays valid across the phase.
- Safer: no per-turn routing errors inside a complex phase.

### Cacheable prefix (byte-identical within a phase)

- Layer 0: agent identity and core rules, ~200 tokens. Constant for all sessions.
- Layer 1: phase instructions, ~150 tokens. Constant within a phase.
- Layer 2: phase tool schemas, ~200–400 tokens. Constant within a phase.
- Layer 3: project memory snapshot, ~500 tokens. Constant within a session (the frozen snapshot from B45).

Rule: nothing dynamic goes in the prefix. Task text, entity context, and tool results go after the cache boundary in the user message. One changed byte breaks the cache.

### Cache invalidation points

- Phase change: Layers 1 and 2 change.
- Session start: Layer 3 changes.
- System update: Layer 0 changes (rare).
At most 3–4 writes per session.

### Savings example (source estimate)

15-turn EXECUTE phase with 1,500-token prefix:
- No cache: 15 x 1,500 = 22,500 prefix tokens at full price.
- With cache: 1,500 + 14 x 150 = 3,600 equivalent tokens. 84% saved on the prefix.

### Cache-aware routing rule

1. Primary: complexity signals from B50.
2. Secondary: cache continuity. If the last phase used Tier 2 and the case is borderline Tier 2/3, stay Tier 2.

Never switch tiers mid-phase unless the complexity signal is clearly overwhelming (for example one frontier-only subtask inside a mid-tier phase).

### Routing x cache table

| Phase | Tier | Cache | Gain |
| --- | --- | --- | --- |
| ORIENT | 1 fixed | hit after turn 1 | routing + 84% prefix |
| PLAN | 2 fixed | hit | prefix |
| EXECUTE simple | 1 fixed for phase | hit | routing + prefix |
| EXECUTE complex | 3 fixed for phase | hit | prefix only |
| VERIFY | 1 fixed | hit | routing + prefix |

### Dial

Roughly 25–35% savings at 99.5% quality, up to 70% at 95% quality. Combined with semantic caching and compaction: 70–80% lower cost per query versus all-frontier.

## Impact (source estimates)

Gets both levers at once: routing savings on 85–90% of turns, plus 70–85% saved on prefix tokens.
