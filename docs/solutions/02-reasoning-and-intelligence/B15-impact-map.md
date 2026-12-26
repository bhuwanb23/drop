# B15 · Incomplete Multi-File Understanding — Solution

Severity: HIGH. Category: 2 Reasoning and intelligence.

## Problem

- Incomplete file coverage: 11–15%.
- Incomplete multi-file work: 4–7%.
- Agent edits one file and misses callers, tests, configs, and type updates.

## Solution: Pre-Edit Impact Map (PEIM)

Build a full dependency map from the graph before the first edit. The agent reviews and confirms it.

### Impact map per edited entity

- callers (depth 2)
- covering tests
- type consumers (may need update on signature change)
- config references by string
- doc references
- cross-language consumers (in a monorepo)
- risk score

```
generate_impact_map(plan):
  for item in plan.edit_plan:
    entity = graph.get(item.entity)
    map[entity.id] = { callers, tests, type_consumers, config_refs,
                       doc_refs, cross_language, risk }
```

### Impact-aware checklist

Inject before the first edit and tick off as work completes:

```
[IMPACT MAP - validateToken() in auth.ts]
MUST EDIT: auth.ts validateToken; protected.ts useAuth; auth.d.ts TokenPayload
MUST VERIFY PASS: tests/auth.test.ts; tests/integration/auth.test.ts
REVIEW ONLY: docs/auth.md; config/auth.json
OUT OF SCOPE: services/user.ts; routes/public.ts
```

The harness blocks "done" until every MUST EDIT item is ticked.

### Cross-language tracing

- API handler: read the OpenAPI signature, then find frontend consumers by path + method.
- Shared type: find the protobuf or schema definition, then its consumers.
