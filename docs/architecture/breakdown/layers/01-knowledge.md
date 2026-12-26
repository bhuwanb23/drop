# Layer 1 — Knowledge Layer

Image: [PNG](../images/layer-01-knowledge.png) · [SVG](../images/layer-01-knowledge.svg)

Purpose: tell the agent what exists in the code without reading whole files or running broad searches.

```mermaid
flowchart LR
  Q["Question or task"] --> R{"3-tier retrieval"}
  R -->|T1| AST["Tree-sitter AST index (under 10ms)"]
  R -->|T2| BM25["SQLite FTS5 BM25 (under 50ms)"]
  R -->|T3| SEM["Local ONNX embeddings (semantic)"]
  AST --> RRF["Reciprocal Rank Fusion"]
  BM25 --> RRF
  SEM --> RRF
  RRF --> GCD["GCD: signature -> body -> full file"]
  GCD --> OUT["Minimal context for the model"]
```

## Parts

| Part | Bottleneck | Job |
| --- | --- | --- |
| AST graph extraction | B01 | Parse code entities, imports, calls with Tree-sitter |
| ReadCache + LSP on demand | B02 | Cache reads; call language server only when needed |
| Hybrid retrieval (RRF) | B03 | Combine AST, BM25, and semantic search; 98% fewer tokens than grep (source estimate) |
| Louvain communities | B03 | Group code into functional clusters; skip grep-style hunting |
| GCD — Graduated Context Delivery | B01 | Return signature first; body or file only on request (400x savings, source estimate) |
| DFPEP | B55 | Dependency map before any edit |
| GAPMS | B45 | Project memory in SQLite FTS5, git-commit anchored |

## Inputs and outputs

- In: entity names, natural language questions, edited entity IDs.
- Out: ranked entities, signatures, bodies, dependency lists, project memories.

## Rules

- Prefer the smallest context that answers the question.
- Read cache is invalidated by file hash and graph reindex.
- GAPMS uses a frozen snapshot for the session and refetches after a commit.

## Used by

ORIENT and PLAN for discovery; EXECUTE for pre-edit dependency maps; SIM for location and coverage checks.

## Details

`../../../solutions/01-token-and-cost/shared-architecture.md`
`../../../solutions/11-business-logic-domain/B55-dependency-mandate.md`
`../../../solutions/08-context-window-engineering/B45-project-memory.md`
