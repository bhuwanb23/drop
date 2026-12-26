# B03 · Grep-and-Read Explosion — Solution

Severity: HIGH. Category: 1 Token and cost.

## Problem

- Grep -> read-all: ~95,000 tokens per query.
- Known fix: hybrid retrieval ~1,900 tokens (98% fewer) at 99% quality.

## Solution: Multi-strategy hybrid retrieval cascade

Cheapest first:

1. Graph traversal (0 tokens, <1ms): callers, callees, imports, type hierarchy.
2. SQLite FTS5 (0 tokens, <5ms): keyword match with BM25 rank.
3. Semantic embeddings (0 tokens, <50ms): local SentenceTransformers model.
4. Targeted file read (tokens, last resort): string interpolation, dynamic dispatch, configs.

## Fusion algorithm

- Classify query: structural | semantic | textual | mixed.
- Structural: graph traverse. If confidence > 0.9, return.
- Else: BM25 top 20 + semantic top 20.
- Merge with Reciprocal Rank Fusion (k=60).
- Return top 5 as signature + context snippet, not whole files.

```
hybrid_search(query):
  type = classify(query)
  if type == structural:
    r = graph.traverse(query)
    if r.confidence > 0.9: return r
  bm25 = fts.search(query, limit=20)
  sem = embeddings.search(query, limit=20)
  fused = RRF(bm25, sem, k=60)
  return fused.top(5).map(e => e.signature + e.snippet)
```

## Cost comparison (source table)

| Method | Tokens | Latency | Quality |
| --- | --- | --- | --- |
| Grep + read all | ~95,000 | 2–5s | 85% |
| BM25 only | ~3,000 | <10ms | 88% |
| Embedding only | ~2,500 | <50ms | 90% |
| BM25 + embedding | ~1,900 | <60ms | 99% |
| Graph + BM25 + embedding | ~500 | <60ms | 99.5%+ |

## Note

Values are from the source response. They are estimates, not local measurements.
