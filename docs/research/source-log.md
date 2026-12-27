# Source Log

Where each pasted response was stored. Split by category per `PROCESS.md`.

| Response | Topic | Stored in |
| --- | --- | --- |
| 1 | Project setup, rules, v1 register | `principles/`, `bottlenecks/bottleneck-register.md` (history), `decisions/`, `workstreams/`, `technologies/`, `investigations/jcode-architecture.md` |
| 2 | Efficiency synthesis, layers, OpenCode | `research/agent-efficiency-research.md`, `bottlenecks/priority-revision.md`, `investigations/opencode-as-foundation.md`, `analysis/ai-vs-user-needs.md` |
| 3 | Complete map, B01–B27 | `bottlenecks/categories/01–04`, `research/complete-bottleneck-map.md`, `analysis/vision-to-bottlenecks.md` |
| 4 | Missing parts, B28–B60, attack plan | `bottlenecks/categories/05–11`, `architecture/attack-plan.md`, `bottlenecks/complete-register-v3.md` |
| 5 | Cross-reference vs 300 external items, B61–B75 | `bottlenecks/categories/12–15`, `analysis/coverage-cross-reference.md`, updated `attack-plan.md`, register, index |
| 6 | Solution architecture for Category 1 (B01–B08) | `solutions/01-token-and-cost/` (one file per bottleneck + shared architecture) |
| 7 | Solution architecture for Category 2 (B09–B15) | `solutions/02-reasoning-and-intelligence/` (one file per bottleneck, B09 expanded split, + shared control plane) |
| 8 | Solution architecture for Category 3 (B16–B24) | `solutions/03-user-experience/` (one file per bottleneck + shared integration map) |
| 9 | Solution architecture for Category 4 (B25–B27) | `solutions/04-harness-and-infrastructure/` (B25, B26, B27 + unified harness) |
| 10 | Solution architecture for Category 5 (B28–B32) | `solutions/05-developer-agent-misalignment/` (B28–B32 + shared intent alignment layer) |
| 11 | Solution architecture for Category 6 (B33–B36) | `solutions/06-tool-use-failures/` (B33–B36 + shared Tool Reliability Layer) |
| 12 | Solution architecture for Category 7 (B37–B40) | `solutions/07-safety-and-operations/` (B37–B40 + shared Safety Enforcement Layer) |
| 13 | Solution architecture for Category 8 (B41–B45), Rust | `solutions/08-context-window-engineering/` (B41–B45 + shared Context Sovereignty Layer) |
| 14 | Solution architecture for Category 9 (B46–B49), design only | `solutions/09-multi-agent-coordination/` (B46–B49 + shared coordination architecture) |
| 15 | Solution architecture for Category 10 (B50–B53), design only | `solutions/10-model-routing-economics/` (B50–B53 + shared routing and budget architecture) |
| 16 | Solution architecture for Category 11 (B54–B60), design only | `solutions/11-business-logic-domain/` (B54–B60 + shared Domain Fidelity Layer) |
| 17 | Solution architecture for Category 12 (B61–B64), design only | `solutions/12-edit-mechanics-quality/` (B61–B64 + shared Edit Integrity Layer) |
| 18 | Solution architecture for Category 13 (B65–B67), design only | `solutions/13-verification-integrity/` (B65–B67 + shared Verification Integrity System) |
| 19 | Solution architecture for Category 14 (B68–B72), design only | `solutions/14-environment-process/` (B68–B72 + shared Environment & Process Control Architecture) |
| 20 | Solution architecture for Category 15 (B73–B75), design only | `solutions/15-domain-specific-blind-spots/` (B73–B75 + shared Domain Perception Extension Layer); full layer map in `architecture/solution-layers.md` |
| 21 | Complete pre-implementation spec: Rust + Ollama stack, model tiers, prompts, 16 tools, TDG, PEVG, gists, CompletionEvidence, closed decisions, integration, build order, tests, config, release checks | `technologies/rust-ollama-stack.md`, `technologies/ollama-model-tiers.md`, `spec/README.md` (12 topic files), `decisions/decision-register.md` |
| 22 | Implementation plan overview: 17 phases, sub-phases, gates, summary table, milestones | `plan/README.md`, `plan/phases/00-workspace-foundation.md` to `17-hardening.md` |
| 23 | Sub-phase 0.1 guide: Cargo workspace scaffold, 9 crate boundaries, dependency choices, pinning, profiles, checks | `plan/subphases/00-workspace-foundation/0.1-cargo-workspace-scaffold.md`; code: `Cargo.toml`, `crates/*` |
| 24 | Sub-phase 0.2 guide: SQLite schema, PRAGMAs, 25 base tables + 2 FTS5, indices, triggers, init and versioning | `plan/subphases/00-workspace-foundation/0.2-sqlite-schema.md`; code: `crates/agent-core/src/db/` |
| 25 | Sub-phase 0.3 guide: config system, 9 sections, 66 fields, layered resolution, validation, `agent config init` | `plan/subphases/00-workspace-foundation/0.3-config-system.md`; code: `crates/agent-core/src/config/` |
| 26 | Sub-phase 0.4 guide: shared types, 11 groups, identifiers, string forms, unified `AgentError`, serialization | `plan/subphases/00-workspace-foundation/0.4-shared-types.md`; code: `crates/agent-core/src/types/` |
| 27 | Sub-phase 0.5 guide: CLI skeleton, clap 4 commands, global flags, exit codes 0-5, signals, stubs, real config/session/index checks | `plan/subphases/00-workspace-foundation/0.5-cli-skeleton.md`; code: `crates/agent-cli/` |
| 28 | Sub-phase 0.6 guide: TUI skeleton, ratatui/crossterm, five regions, static placeholder state, 100 ms event loop, help popup, minimum size guard, channels, TestBackend tests | `plan/subphases/00-workspace-foundation/0.6-tui-skeleton.md`; code: `crates/agent-cli/src/tui/` |
| 29 | Sub-phase 0.7 guide: logging and action trace, TraceEvent taxonomy, Tracer, evidence hashes, trace_payloads, PEVG computation, TUI log integration, diagnostic logging, tests | `plan/subphases/00-workspace-foundation/0.7-logging-action-trace.md`; code: `crates/agent-core/src/trace/`, `crates/agent-cli/tests/session_lifecycle.rs` |
