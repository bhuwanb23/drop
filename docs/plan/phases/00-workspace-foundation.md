# Phase 0 — Workspace Foundation

Goal: a compiling Rust workspace with the database, config, and CLI skeleton. Nothing runs yet, but everything has a home.

Status: 0.1 through 0.7 done. Phase 0 is complete. Sub-phase docs live under `../../subphases/00-workspace-foundation/`.

- [0.1 Cargo workspace scaffold](../../subphases/00-workspace-foundation/0.1-cargo-workspace-scaffold.md) — done.
- [0.2 SQLite schema](../../subphases/00-workspace-foundation/0.2-sqlite-schema.md) — done. Running `agent` creates `.agent/agent.db` with 25 base tables, 2 FTS5 tables, 34 indices, 6 triggers, and 6 PRAGMAs.
- [0.3 Config system](../../subphases/00-workspace-foundation/0.3-config-system.md) — done. 9 sections, 66 fields, env overrides, validation, `agent config init`.
- [0.4 Shared types](../../subphases/00-workspace-foundation/0.4-shared-types.md) — done. 11 groups of data types, identifiers, unified `AgentError`, 9 type tests.
- [0.5 CLI skeleton](../../subphases/00-workspace-foundation/0.5-cli-skeleton.md) — done. clap 4 commands (`run`, `session`, `config`, `index`), global flags, exit codes, signals, config/session/index real checks, stubs for Phase 1+.
- [0.6 TUI skeleton](../../subphases/00-workspace-foundation/0.6-tui-skeleton.md) — done. ratatui + crossterm shell with title bar, phase bar, status bar, log/info panels, footer, help popup, 100 ms event loop, minimum size guard, channels, and 8 TestBackend tests. `agent run` opens it in an interactive terminal.
- [0.7 Logging and action trace](../../subphases/00-workspace-foundation/0.7-logging-action-trace.md) — done. Schema v2 with migration, `Tracer` for 20 event variants, evidence hashes, large payload offload, PEVG, TUI log/state channels, real session start/end rows, `RUST_LOG` diagnostics, 7 trace tests, event coverage test, TUI banner test, and 2 integration tests.

| Sub-phase | What gets built |
| --- | --- |
| 0.1 | Cargo workspace scaffold: all 9 crates created, `Cargo.toml` with all dependencies pinned |
| 0.2 | SQLite schema: full `agent.db` schema applied on first run (all 20+ tables from the spec) |
| 0.3 | Config system: `.agent/config.toml` parser, all fields with defaults, checks on load |
| 0.4 | Shared types: `TaskPlan`, `TDGNode`, `CompletionEvidence`, `BudgetState`, `Phase`, and others in `agent-core/src/types.rs` |
| 0.5 | CLI skeleton: `clap` commands `agent run`, `agent session list`, `agent config init`, `agent index rebuild` wired as stubs |
| 0.6 | TUI skeleton: `ratatui` layout with phase bar, turn counter, budget bar, log panel. Shows static placeholder data. |
| 0.7 | Logging and action trace: structured log to the `action_trace` table on every important event |

## Phase 0 gate

- `cargo build --workspace` succeeds.
- `agent config init` creates `.agent/config.toml`.
- `agent session list` queries the DB and returns an empty list.

## Related files

- `../README.md` — plan overview.
- `../../spec/config.md` — config file schema.
- `../../technologies/rust-ollama-stack.md` — workspace members and dependencies.
