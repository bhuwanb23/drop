# B01 · Massive File Over-Reading — Solution

Severity: CRITICAL. Category: 1 Token and cost.

## Problem

- 1,000-line file = ~12,000 tokens. Needed: ~30-token function signature.
- ~400x waste per read.

## Solution: Hybrid AST-Graph Extraction Engine

Three-tier retrieval. The agent never sees raw files unless it asks.

### Tier 1: Structural index (Tree-sitter AST)

- Parse code into AST; extract functions, classes, methods.
- Add semantic embeddings per chunk for search by meaning.
- Re-index only changed files (incremental).

Entity record:

```
{
  type: function | class | method | interface | type,
  name, signature, file, line_range, byte_range,
  docstring, imports, calls, called_by,
  complexity, hash
}
```

### Tier 2: Knowledge graph (GitNexus-inspired)

- Precompute dependencies, call chains, relations into a graph.
- Resolves chains like `user.address.getCity().save()` at each hop.
- Codebase-Memory: Tree-sitter graph in SQLite, 66 languages, 14 query tools via MCP, kept fresh by file watch + content hash.

### Tier 3: Semantic + LSP hybrid (ABCoder-inspired)

- Tree-sitter = fast structure. LSP = semantic queries on demand.
- LSP is slow per symbol (JSON-RPC), so use it only for things Tree-sitter cannot resolve: dynamic dispatch, polymorphism, runtime injection.

## Read protocol (Graduated Context Delivery)

1. Match index -> return signature + docstring (~30 tokens). Default stops here.
2. Agent asks for body -> return only the AST body (~200 tokens).
3. Agent asks for full file -> serve file (~12,000 tokens). Gated.

Latency targets: <1ms index, <10ms AST extract, <50ms semantic search.

## Community detection

- Multi-phase Tree-sitter pipeline, parallel workers, 6-strategy call resolution, Louvain clustering.
- Agent can ask "show me the auth community" and get a cluster, not scattered files.
