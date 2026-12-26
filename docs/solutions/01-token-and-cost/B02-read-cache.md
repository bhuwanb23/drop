# B02 · Repeated Re-Reading — Solution

Severity: CRITICAL. Category: 1 Token and cost.

## Problem

- Multi-turn loops re-read the same file 3–10x.
- No signal says "you already have this."

## Solution: Content-addressed read cache with staleness detection

Cache entry fields:

```
entity_id, content, tokens,
turn_read, turn_modified,
file_hash, in_context, stale
```

## Algorithm

```
guarded_read(entity_id):
  cached = cache.get(entity_id)
  current_hash = hash_file_range(entity_id)

  if cached and cached.file_hash == current_hash:
    if cached.in_context: return SKIP("already in context")
    else: return cached.content          // re-inject, no disk read
  elif cached and cached.file_hash != current_hash:
    return DELTA(diff(cached.content, current))
  else:
    content = extract_entity(entity_id)
    cache.set(entity_id, content)
    return content
```

Three responses:

1. SKIP: content is already in context, 0 tokens.
2. DELTA: file changed, send only the diff (~10–50 tokens vs 500+).
3. FULL: first read, return and cache.

## Invalidation

- File watcher + content hashing.
- When the graph sees a file change, mark its cache entries stale.

## Savings

- On a 20-turn session: 30–60% of read tokens saved.
