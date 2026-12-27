# Rust + Ollama Tech Stack (Resolved)

Source: response 21, Part 1 and the final stack summary. See `research/source-log.md`.

This is the chosen implementation stack. It is a design decision, not built code. Version numbers are source estimates and need a check at implementation time.

## Core choices

- Language: Rust, 2021 edition, one Cargo workspace, 9 crates.
- Models: Ollama only. No cloud API calls.
- Runtime: Tokio for async work. Rayon for CPU-bound work (indexing, Louvain).
- Storage: SQLite via `rusqlite` (bundled, so FTS5 is included).
- Search: `tantivy` for BM25 full-text, Ollama embeddings for semantic search.
- Parsing: `tree-sitter` with grammars for 12 languages, plus `sqlparser` for migration SQL.
- MCP: `rmcp` (stdio and Streamable HTTP).
- Browser: `chromiumoxide` is optional, behind the `browser` feature flag. It drives a system Chromium. No browser binary is bundled.
- CLI/TUI: `clap`, `ratatui`, `crossterm`.

## Workspace members

```
crates/agent-core
crates/agent-cli
crates/knowledge
crates/session
crates/tools
crates/verification
crates/environment
crates/domain
crates/mcp-server
```

## Full `Cargo.toml` (workspace root)

```toml
[workspace]
members = [
    "crates/agent-core",
    "crates/agent-cli",
    "crates/knowledge",
    "crates/session",
    "crates/tools",
    "crates/verification",
    "crates/environment",
    "crates/domain",
    "crates/mcp-server",
]
resolver = "2"

[workspace.package]
edition   = "2021"
version   = "0.1.0"
license   = "MIT"
authors   = ["Agent"]

[workspace.dependencies]

# ─── ASYNC RUNTIME ───────────────────────────────────────────────────────────
tokio        = { version = "1",    features = ["full"] }
tokio-stream = { version = "0.1",  features = ["full"] }
rayon        = "1"                     # CPU-bound parallelism (indexing, Louvain)

# ─── SERIALIZATION ───────────────────────────────────────────────────────────
serde        = { version = "1",    features = ["derive"] }
serde_json   = "1"
toml         = "0.8"

# ─── ERROR HANDLING ──────────────────────────────────────────────────────────
anyhow       = "1"
thiserror    = "1"

# ─── STORAGE ─────────────────────────────────────────────────────────────────
rusqlite     = { version = "0.31", features = ["bundled", "vtab", "array"] }
# FTS5 is included in the bundled feature above — no extra dep needed

# ─── LLM CLIENT — OLLAMA ─────────────────────────────────────────────────────
# Primary: ollama-rs — typed async client, streaming, tool calling, structured output
ollama-rs    = { version = "0.2",  features = ["stream", "macros"] }
# Note: ollama-rs speaks the native Ollama REST API at http://localhost:11434
# Streaming tool calls supported since Ollama v0.4 (May 2025)

# ─── MCP ─────────────────────────────────────────────────────────────────────
# Official Rust MCP SDK — stdio + Streamable HTTP transports
rmcp         = { version = "0.3",  features = ["server", "client", "macros"] }

# ─── KNOWLEDGE LAYER ─────────────────────────────────────────────────────────
tree-sitter       = "0.22"
tree-sitter-rust  = "0.21"
tree-sitter-python = "0.21"
tree-sitter-typescript = "0.21"
tree-sitter-javascript = "0.21"
tree-sitter-go    = "0.21"
tree-sitter-java  = "0.21"
tree-sitter-c     = "0.21"
tree-sitter-cpp   = "0.21"
tree-sitter-ruby  = "0.21"
tree-sitter-toml  = "0.21"
tree-sitter-json  = "0.21"
tree-sitter-yaml  = "0.21"
tree-sitter-sql   = "0.2"
tantivy      = "0.21"              # BM25 full-text search engine
fastembed    = "3"                 # local ONNX embeddings — all-MiniLM-L6-v2 (22MB)
# Embedding model downloaded on first run to .agent/models/ — not bundled in binary
sqlparser    = "0.49"             # SQL DDL AST for SAMI migration parsing

# ─── GIT ─────────────────────────────────────────────────────────────────────
git2         = { version = "0.18", features = ["vendored-openssl"] }

# ─── BROWSER (VVP — Phase 2+) ────────────────────────────────────────────────
chromiumoxide = { version = "0.7", optional = true }
# Drives system-installed Chromium via CDP. No bundled browser binary.
# Optional: disabled in CI environments where Chromium is unavailable.

# ─── HTTP / NETWORK ──────────────────────────────────────────────────────────
reqwest      = { version = "0.12", features = ["json", "stream"] }

# ─── CLI / TUI ───────────────────────────────────────────────────────────────
clap         = { version = "4",    features = ["derive", "env"] }
ratatui      = "0.26"
crossterm    = "0.27"              # TUI backend
owo-colors   = "4"                 # ANSI color for non-TUI output

# ─── FILESYSTEM ──────────────────────────────────────────────────────────────
notify       = "6"                 # file watching (inotify/kqueue/FSEvents)
tempfile     = "3"
walkdir      = "2"
ignore       = "0.4"               # respects .gitignore when walking

# ─── CONCURRENCY ANALYSIS ────────────────────────────────────────────────────
# No runtime dep — CSAS shells out to `cargo test`, `go test -race`, etc.
# Language-native race detectors are external tools, not Rust crates.

# ─── UTILITIES ───────────────────────────────────────────────────────────────
regex        = "1"
uuid         = { version = "1",    features = ["v4"] }
chrono       = { version = "0.4",  features = ["serde"] }
sha2         = "0.10"              # evidence hashing (OATSV action trace)
hex          = "0.4"
base64       = "0.21"
strsim       = "0.11"             # Levenshtein / edit distance for SCSG typosquatting

# ─── HTTP SERVER (MCP HTTP transport + internal) ─────────────────────────────
axum         = { version = "0.7",  features = ["http2", "ws"] }
tower        = "0.4"
tower-http   = { version = "0.5",  features = ["cors"] }

[workspace.features]
browser = ["chromiumoxide"]        # opt-in VVP Layer 1

[profile.release]
opt-level     = 3
lto           = "thin"
codegen-units = 1
strip         = "symbols"

[profile.dev]
opt-level     = 0
debug         = true
```

## Key constraints

- Zero cloud API calls.
- Zero Python in the agent.
- Zero JavaScript in the agent binary.
- All models go through Ollama.
- External tools (Chromium, `axe-cli`, `rustfmt`, `git`, race detectors) are called as subprocesses.

## Related files

- `technologies/ollama-model-tiers.md` — hardware tiers and model choice.
- `spec/config.md` — `.agent/config.toml` schema.
- `spec/build-order.md` — crate build order.
