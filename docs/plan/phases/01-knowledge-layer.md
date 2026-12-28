# Phase 1 — Knowledge Layer

Goal: the agent can understand a codebase. Entity extraction, search, and graph analysis work. No model calls yet. This is pure static analysis.

| Sub-phase | What gets built |
| --- | --- |
| 1.1 | Tree-sitter multi-language parser: AST extraction for Rust, Python, TypeScript, JavaScript, Go, Java, C/C++, Ruby (8 languages) — **Done** ([record](../subphases/01-knowledge-layer/1.1-tree-sitter-parser.md)) |
| 1.2 | Entity extractor: functions, structs, classes, modules, impls into `code_entities` with signatures, line ranges, body hashes — **Done** ([record](../subphases/01-knowledge-layer/1.2-entity-extractor.md)) |
| 1.3 | Import and call graph: `entity_edges` table filled with `Calls`, `Imports`, `Implements` edges from AST analysis — **Done** ([record](../subphases/01-knowledge-layer/1.3-import-call-graph.md)) |
| 1.4 | BM25 full-text index: Tantivy index over entity names and signatures, updated as files change — **Done** ([record](../subphases/01-knowledge-layer/1.4-bm25-search.md)) |
| 1.5 | Semantic embedding index: `nomic-embed-text` via Ollama (fallback `fastembed`), stored in `entity_embeddings` — **Done** ([record](../subphases/01-knowledge-layer/1.5-semantic-embeddings.md)) |
| 1.6 | RRF hybrid search: `search_code` fusion of BM25 + semantic, GCD read tools (`get_entity`/`get_file`/`get_callers`), ReadCache — **Done** ([record](../subphases/01-knowledge-layer/1.6-rrf-hybrid-search.md)) |
| 1.7 | Louvain community detection over the edge graph: `community_id` assignment (0 = isolated), hub-based naming, per-community stats, CLI status block — **Done** ([record](../subphases/01-knowledge-layer/1.7-louvain-communities.md)) |
| 1.8 | Graduated Context Delivery: central `GcdLayer` with Tier 1/2/3 payloads, token budgets + truncation, language-aware extraction, freshness metadata, differential upgrades + same-tier suppression, aggregate slot budget — **Done** ([record](../subphases/01-knowledge-layer/1.8-graduated-context-delivery.md)) |
| 1.9 | ReadCache completion: schema v9 stat/stale columns, two-stage stat→hash staleness + `previous_hash`, lazy flushing, LRU eviction, session restore, EIL Stage-1 check, `notify` watcher → debounced events → batched reindex drain — **Done** ([record](../subphases/01-knowledge-layer/1.9-readcache.md)) |
| 1.10 | Schema graph (SAMI base): migration discovery (8 frameworks), sqlparser DDL parse, topo composition, stable-ID persistence (schema v10/v11), lock-risk classification, SQLite live probe + drift reconcile, ORM `Migrates` edges, Phase-11 query interface — **Done** ([record](../subphases/01-knowledge-layer/1.10-schema-graph.md)) |
| 1.11 | DFPEP graph walk: intent-classified BFS over the edge graph (5 directions, community-bounded, hub-capped), Tier A/B/C + must_edit, topological edit order with parallel groups and cycle grouping, schema-graph impact, SQLite result cache (schema v12) — **Done** ([record](../subphases/01-knowledge-layer/1.11-dfpep-graph-walk.md)) |
| 1.12 | Index rebuild capstone: 11-stage IndexPipeline (`PipelineProgress` events + `StageResult` fatal/skip policy, `--no-schema`), Stage-10 verification V1–V11, Stage-11 `_schema_meta.index_metadata` record (schema v13), real `index clear`, session-start incremental reindex spawn, completed `index status` — **Done** ([record](../subphases/01-knowledge-layer/1.12-index-rebuild.md)) |
| 1.6 | RRF hybrid search: Reciprocal Rank Fusion of BM25 and semantic scores. `search_code` returns ranked results. |
| 1.7 | Louvain community detection: code graph split into functional communities. `community_id` set on all entities. |
| 1.8 | GCD (graduated context delivery): signature-only, body, or full-file tiers, enforced on all entity reads |
| 1.9 | ReadCache: file hash tracking, stale detection, cache clear on `notify` file-watch events |
| 1.10 | Schema graph (SAMI base): parse SQL migration files with `sqlparser`, fill `schema_tables`, `schema_columns`, `schema_constraints` |
| 1.11 | DFPEP graph walk: given an entity, return the ordered list of entities that must also change |
| 1.12 | `agent index rebuild`: walk the project, re-index all entities, rebuild the community graph |

**Phase 1 complete** (1.12, 2026-12-28): all twelve sub-phases
Done; own-workspace gate indexes 1807 entities in 4.67s with
no Fail verification checks (see the 1.12 record).

## Phase 1 gate

- `agent index rebuild` finishes on a 1,000-file Rust repo in under 30s (source estimate).
- `search_code` returns ranked results.
- Louvain communities are filled and can be queried.
- Schema tables are filled from SQL migration files.

## Related files

- `../README.md` — plan overview.
- `../../architecture/breakdown/layers/01-knowledge.md` — layer design.
- `../../solutions/01-token-and-cost/` — B01–B03.
