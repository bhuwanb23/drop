# Implementation Plan — Overview

Source: response 22. See `../research/source-log.md`.

This plan has 17 phases (0–17). The source calls it 120 sub-phases, but its own tables list 146 sub-phase rows. The source says the plan covers all 75 bottlenecks across all 15 categories. It is docs only. No code exists yet.

## How to read this plan

- One **Phase** gives a working, testable milestone.
- One **Sub-Phase** is one focused work session.
- Phases build on each other in order.
- A phase starts only after the previous **phase gate** passes.
- The phase gate is the smallest working state needed to move on.

## Phase files

| Phase | File | Name | Key output | Gate |
| --- | --- | --- | --- | --- |
| 0 | `phases/00-workspace-foundation.md` | Workspace foundation | Compiling workspace, DB schema, CLI skeleton | `cargo build` passes |
| 1 | `phases/01-knowledge-layer.md` | Knowledge layer | Code understanding, search, graph | Index 1K files in under 30s |
| 2 | `phases/02-ollama-client.md` | Ollama client | Model calls, streaming, tools | First streamed reply |
| 3 | `phases/03-core-harness.md` | Core harness | **MVP: first working agent** | One task runs end to end |
| 4 | `phases/04-session-monitor.md` | SIM | Per-turn checks, loop stop | No endless loops |
| 5 | `phases/05-intent-alignment.md` | Intent alignment | Scope, constraints, completion gate | Out-of-scope edits blocked |
| 6 | `phases/06-safety-enforcement.md` | Safety enforcement | Command safety, SAST, injection defense | ISGC catches SQL injection |
| 7 | `phases/07-context-sovereignty.md` | Context sovereignty | Compaction, project memory, pinned rules | 30-turn session stays stable |
| 8 | `phases/08-cost-governance.md` | Cost governance | Model routing, budget limits | Budget hard stop fires |
| 9 | `phases/09-edit-integrity.md` | Edit integrity | Safe writes, fuzzy match, no placeholders | `Cargo.lock` edit blocked |
| 10 | `phases/10-verification-integrity.md` | Verification integrity | BARD, TETIS, EOSB, VFEP | Test weakening blocked |
| 11 | `phases/11-environment-process.md` | Environment and process | Error source, process control, git, DB | Interactive hangs removed |
| 12 | `phases/12-business-logic.md` | Business logic | Constraints, small edits, API checks | No over-engineering |
| 13 | `phases/13-domain-perception.md` | Domain perception | Race detection, supply chain, visual | Typosquatting blocked |
| 14 | `phases/14-trl-completion.md` | TRL completion | Full 7-stage tool pipeline | Duplicate calls cached |
| 15 | `phases/15-multi-agent.md` | Multi-agent | Parallel workers, coordination | 3-worker parallel task |
| 16 | `phases/16-mcp-server.md` | MCP server | Editor integration | Claude Desktop connects |
| 17 | `phases/17-hardening.md` | Hardening | Tests, benchmarks, v0.1.0 | 9 of 9 ship checks pass |

## Sub-phase docs and build status

Detailed guides and status for each sub-phase live under `subphases/<phase-folder>/`.

| Sub-phase | Doc | Status |
| --- | --- | --- |
| 0.1 | `subphases/00-workspace-foundation/0.1-cargo-workspace-scaffold.md` | Done |
| 0.2 | `subphases/00-workspace-foundation/0.2-sqlite-schema.md` | Done |
| 0.3 | `subphases/00-workspace-foundation/0.3-config-system.md` | Done |
| 0.4 | `subphases/00-workspace-foundation/0.4-shared-types.md` | Done |
| 0.5 | `subphases/00-workspace-foundation/0.5-cli-skeleton.md` | Done |
| 0.6 | `subphases/00-workspace-foundation/0.6-tui-skeleton.md` | Done |
| 0.7 | `subphases/00-workspace-foundation/0.7-logging-action-trace.md` | Done |
| 1.1 | `subphases/01-knowledge-layer/1.1-tree-sitter-parser.md` | Done |
| 1.2 | `subphases/01-knowledge-layer/1.2-entity-extractor.md` | Done |
| 1.3 | `subphases/01-knowledge-layer/1.3-import-call-graph.md` | Done |
| 1.4 | `subphases/01-knowledge-layer/1.4-bm25-search.md` | Done |
| 1.5 | `subphases/01-knowledge-layer/1.5-semantic-embeddings.md` | Done |
| 1.6 | `subphases/01-knowledge-layer/1.6-rrf-hybrid-search.md` | Done |
| 1.7 | `subphases/01-knowledge-layer/1.7-louvain-communities.md` | Done |
| 1.8 | `subphases/01-knowledge-layer/1.8-graduated-context-delivery.md` | Done |
| 1.9 | `subphases/01-knowledge-layer/1.9-readcache.md` | Done |
| 1.10 | `subphases/01-knowledge-layer/1.10-schema-graph.md` | Done |
| 1.11 | `subphases/01-knowledge-layer/1.11-dfpep-graph-walk.md` | Done |
| 1.12 | `subphases/01-knowledge-layer/1.12-index-rebuild.md` | Done |
| 2.1 | `subphases/02-ollama-client/2.1-ollama-health-check.md` | Done |
| 2.2 | `subphases/02-ollama-client/2.2-model-tier-detection.md` | Done |
| 2.3 | `subphases/02-ollama-client/2.3-llmclient-wrapper.md` | Done |
| 2.4 | `subphases/02-ollama-client/2.4-tool-calling.md` | Done |
| 2.5 | `subphases/02-ollama-client/2.5-structured-output.md` | Done |
| 2.6 | `subphases/02-ollama-client/2.6-embedding-client.md` | Done |
| 2.7 | `subphases/02-ollama-client/2.7-pull-on-start.md` | Done |
| 3.1 | `subphases/03-core-harness/3.1-pha-state-machine.md` | Done |
| 3.2 | `subphases/03-core-harness/3.2-prompt-injection.md` | Done |
| 3.3 | `subphases/03-core-harness/3.3-tool-dispatch-registry.md` | Done |
| 3.4 | `subphases/03-core-harness/3.4-orient-phase.md` | Done |
| 3.5 | `subphases/03-core-harness/3.5-plan-phase.md` | Done |
| 3.6 | `subphases/03-core-harness/3.6-execute-phase.md` | Done |
| 3.7 | `subphases/03-core-harness/3.7-verify-phase.md` | Done |
| 3.8 | `subphases/03-core-harness/3.8-session-resume.md` | Done |
| 3.9 | `subphases/03-core-harness/3.9-tui-live-data.md` | Done |
| 3.10 | `subphases/03-core-harness/3.10-first-full-run.md` | Done |

## Milestones

| After phase | State | Meaning |
| --- | --- | --- |
| 3 | MVP | First working agent. Simple tasks, local model. |
| 7 | Stable | Long sessions without context collapse. |
| 10 | Trustworthy | Verification cannot be gamed. |
| 12 | Intelligent | Business-aware, minimal, constraint first. |
| 14 | Robust | Every tool call fully checked. |
| 17 | v0.1.0 | Ready for real use. |

## Related files

- `../spec/README.md` — pre-implementation spec (prompts, tools, data shapes, config).
- `../spec/build-order.md` — earlier 9-step build order (P1). This plan expands it.
- `../spec/release-criteria.md` — v0.1.0 gate (P3).
- `../architecture/solution-layers.md` — 15 layers mapped to B01–B75.

## Note on counts

The source text says 120 sub-phases. The tables in the source and in these phase files add up to 146 rows. Use the row list as the real count. All numbers are source estimates.
