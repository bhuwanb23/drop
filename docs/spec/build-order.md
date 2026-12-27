# Build Order and Crate Dependencies (P1)

Source: response 21, Part 6, P1. Each phase needs the earlier phase to compile.

This 9-step order is expanded into 17 phases in `../plan/README.md` (response 22). Use the plan for build sequencing.

## Phase 0 — Workspace skeleton

- `cargo workspace init`.
- Create all 9 crate folders.
- Define shared types in `crates/agent-core/src/types.rs`.

## Phase 1 — Storage foundation (`crates/agent-core`)

- SQLite schema, all tables.
- Config loader for `.agent/config.toml`.
- Shared types: `TaskPlan`, `TDGNode`, `CompletionEvidence`, and others.

## Phase 2 — Knowledge Layer (`crates/knowledge`)

- Tree-sitter multi-language parser.
- AST entity extraction into SQLite `code_entities`.
- Import and call graph into SQLite edges table.
- BM25 index (Tantivy).
- Semantic index (Ollama embeddings, `fastembed` fallback).
- Louvain community detection.
- GCD (graduated context delivery).
- DFPEP (dependency-first pre-edit).

## Phase 3 — Tools Layer (`crates/tools`)

- All 16 tools.
- TRL 7-stage pipeline.
- PECL (process environment control).
- SCSG (supply chain security gate).
- GDES (git discipline).
- SAMI (schema-aware migration intelligence).

## Phase 4 — Session Layer (`crates/session`)

- Ollama client wrapper (`ollama-rs`).
- PHA (phased harness).
- SIM (session monitor, all 7 checks).
- CSL (context sovereignty: compaction, pinned buffer, gists).
- CGL (cost governance: budget, routing).
- IAL (intent alignment: RBAA, HCR, GIAD, IAPAV, DDE).

## Phase 5 — Verification Layer (`crates/verification`)

- EIL (edit integrity, all 5 stages).
- VFEP (4-layer verification stack).
- VIS (TETIS, BARD, EOSB).

## Phase 6 — Environment Layer (`crates/environment`)

- ESCE (error source classification).
- FPIDS (feasibility pre-check).
- SEL (safety enforcement: SCCAG, OATSV, DDCIP, ISGC).

## Phase 7 — Domain Perception Layer (`crates/domain`)

- CSAS (concurrency safety).
- SCSG completion (CVE integration).
- VVP (visual verification, needs the `browser` feature).

## Phase 8 — MCP Server (`crates/mcp-server`)

- MCP protocol via `rmcp`.
- Expose the `run_task` tool.
- stdio and HTTP transports.

## Phase 9 — CLI (`crates/agent-cli`)

- `clap` CLI definition.
- `ratatui` TUI.
- Wire all crates together.
- Output one binary: `agent`.

## Milestones

- Phase 3 is the minimum viable agent: one task, end to end.
- Phases 4–9 add the rest of the 75-bottleneck coverage.
- The implementation plan (next document) will map each bottleneck to its phase.

## Related files

- `../technologies/rust-ollama-stack.md` — workspace members and dependencies.
- `testing.md` — test plan per crate.
- `release-criteria.md` — v0.1.0 gate.
