# Shared Architecture for B01–B08

All eight solutions share one code intelligence layer.

## Layer map

```
CODE INTELLIGENCE LAYER
  Tree-sitter parser | LSP bridge (on-demand) | Embedding engine (SentenceTransformers)
            |
  SQLite knowledge store:
    entities table | edges (calls, imports) | FTS5 index | vectors index
    community clusters | read cache | session state and checkpoints
            |
  Query layer:
    graph_query, search, read_entity, impact, callers, community
    Exposed as MCP tools to any agent
```

## Source basis

- Codebase-Memory: Tree-sitter graph in SQLite via MCP; 10x fewer tokens, 83% quality vs 92% for file exploration.
- Our target: add LSP bridge and BM25 + embedding fusion for 99%+ quality at 10–50x fewer tokens.

## Combined impact estimate (source values)

| Bottleneck | Tokens saved | Method |
| --- | --- | --- |
| B01 | 70–95% of read tokens | AST-targeted extraction |
| B02 | 30–60% of read tokens | Content-addressed cache |
| B03 | 95–98% of search tokens | Hybrid retrieval |
| B04 | 35–60% of post-solution tokens | Confidence-gated termination |
| B05 | 41–66% of reasoning tokens | Directive prompts |
| B06 | 38–50% of harness overhead | Caching + scoping + compaction |
| B07 | Prevents 84% loop failure | Sliding window + checkpoints |
| B08 | 10–30% for high-ratio languages | Language budgets |

- B01–B04 alone: estimated 5–8x total token cut.
- Add B05–B08: estimated 8–12x on typical sessions.
- These are estimates from the source, not measured results.

## Tools and libraries to integrate

- Tree-sitter: parser, 66+ languages, incremental.
- SQLite: graph, FTS5, vectors, cache, sessions.
- SentenceTransformers: local embeddings, no API cost.
- MCP: expose graph tools to any agent.
- LSP: on-demand semantic resolution.
- Louvain/Leiden: community clustering.
