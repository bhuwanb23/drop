# Architecture — `drop` / `agent` workspace

One Rust binary (`agent`) from a 9-crate workspace. Persistent state lives in a
single SQLite file per project: `.agent/agent.db`. Design detail lives in
`docs/architecture/`, contracts in `docs/spec/`, build order in `docs/plan/`.

## Crate dependency graph

```mermaid
flowchart TB
    CLI["agent-cli<br/>(binary: clap CLI + ratatui TUI)"]
    CORE["agent-core<br/>(types, config, db, trace)"]
    KNOW["knowledge<br/>(Phase 1: tree-sitter, graph, search)"]
    SEEK["session<br/>(Phase 2-3: Ollama client, harness)"]
    TOOLS["tools<br/>(Phase 3+: 16 tools, TRL/SEL)"]
    VER["verification<br/>(Phase 9-10: EIL, VIS, VFEP)"]
    ENV["environment<br/>(Phase 11: ESCE, PECL, FPIDS)"]
    DOM["domain<br/>(Phase 13: VVP, CSAS, SCSG)"]
    MCP["mcp-server<br/>(Phase 16: rmcp)"]

    CORE --> KNOW
    KNOW --> SEEK
    KNOW --> TOOLS
    KNOW --> VER
    KNOW --> ENV
    CORE --> DOM
    KNOW --> DOM
    SEEK --> MCP
    KNOW --> MCP
    CORE --> CLI
    KNOW --> CLI
    SEEK --> CLI
    TOOLS --> CLI
    VER --> CLI
    ENV --> CLI
    DOM --> CLI
    MCP --> CLI
```

Arrow `A --> B` means "B depends on A" (B lists A in `[dependencies]`).
`agent-core` depends on nothing internal; every layer crate depends on
`agent-core`, most also on `knowledge`; `agent-cli` is the only crate that
depends on all of them and holds no business logic.

## Layer → crate map (summary)

| Design layer (docs) | Crate |
| --- | --- |
| Foundation: types, config, SQLite, action trace | `agent-core` |
| Knowledge Layer | `knowledge` |
| Phased Harness, SIM, CSL, CGL, IAL | `agent-core` (harness in `session` too) |
| Tool Reliability, Safety Enforcement | `tools` |
| Edit Integrity, Verification Integrity | `verification` |
| Environment & Process Control | `environment` (+ `tools` for PECL/GDES/SAMI) |
| Domain Perception | `domain` (browser behind `--features browser`) |
| Multi-Agent Coordination | `agent-core` / `session` orchestration |
| User Experience (TUI, reports) | `agent-cli` |
| MCP server | `mcp-server` |

## Runtime shape

- Entry: `crates/agent-cli/src/main.rs` → `cli::dispatch` →
  `run` / `session` / `config` / `index` / `completions`.
- A task runs ORIENT → PLAN → EXECUTE → VERIFY, with `agent-core::trace::Tracer`
  recording every action to SQLite and streaming log/state events to the TUI
  over channels; `--ci` (or any non-TTY stdout) skips the TUI.
- Config resolves defaults → `.agent/config.toml` → `AGENT_<SECTION>_<FIELD>`
  environment variables. Secrets are env-only and never persisted.

Phase 0 (workspace, schema, config, types, CLI/TUI skeleton, trace) is
implemented; Phases 1–17 are tracked in `docs/plan/`.
