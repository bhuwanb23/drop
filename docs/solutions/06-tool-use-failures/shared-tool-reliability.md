# Shared Tool Reliability Layer (TRL) for B33–B36

Runs in the Tool Execution Layer of the Phased Harness (B25). Model emits call -> pipeline:

0. Tool resolution (B33): registry lookup, phase scope, alias, fuzzy. Fail -> reject with tool list.
1. Schema validation (B34): required, types, names, enums. Fail -> reject with hint.
2. Semantic validation (B34): file, entity, command, test. Fail -> reject with suggestions.
3. Suppression check (B36): already in context, graph can answer, cache hit. Suppress -> inject answer.
4. Deduplication (B34): same call already ran. Duplicate -> return cached result.
5. Permission check (B23/B25): phase allows tool, action tier, approval. Block or ask user.
6. Execute: sandbox run, capture output + hash, evidence chain (B17), cache update (B02), graph reindex (B01).
7. Result injection + acknowledgment (B35): key facts, pending results. Next response checked for Tool-Skip, fabrication, ignore, contradiction.

Retry budget: 1–2 per error class, then escalate. Metrics emitted per stage.

## Cross-category links

- Category 1: B36 + B02 shared purpose; B34 dedup reinforces B01. Joint tool-layer savings: 20–40% of tool tokens.
- Category 2: B33 guidance helps B11; B35 keeps the agent on evidence (B09).
- Category 3: B35 protects B17 evidence; B34 catches wrong paths before they cause "almost right" (B16).
- Category 4: all of TRL runs inside B25 tool layer; retry budgets feed B25 metrics.
- Category 5: wrong tool can hide overreach (B28); wrong path is a wrong target (B30).

## Impact (source estimates)

| Bottleneck | Metric | Target |
| --- | --- | --- |
| B33 | Hallucinated tools | Removed by registry; alias redirect |
| B34 | Schema / semantic / dup errors | 100% schema caught, 90%+ semantic, 100% dup cached |
| B35 | Skip / ignore / fabricate | Skip and fabricate caught; ignore flagged |
| B36 | Extra tool calls | 15–30% tool tokens saved |

Numbers are source estimates, not measured.
