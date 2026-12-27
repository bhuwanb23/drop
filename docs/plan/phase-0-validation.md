# Phase 0 Validation Report

Date: 2026-12-27 · Binary: `agent 0.1.0` · Method: build gate + unit/integration
tests + binary-driven checks in isolated temp sandbox git repos
(`%TEMP%\agent-phase0-validation\`); the real `.agent/` was never mutated.
Scripts: `target/phase0-validation/` (`db_check.py`, `config_check.ps1`,
`cli_check.ps1`, `phase1_check.py`).

## Verdict

| Section | Automated verdict | Notes |
| --- | --- | --- |
| 1. Build | ✅ Pass after 1 test fix | HARD BLOCKs green: build, clippy (`-D warnings`, also `--all-targets`), fmt, test |
| 2. Database | ✅ Pass with 2 checklist corrections | schema v2 (not 1); FTS query needs rowid join |
| 3. Config | ✅ Pass after 2 fixes | `--json` added; per-field comments added |
| 4. Types | ✅ Pass with 3 checklist corrections | ESCE letters; `:` in prefixes; 0 `todo!()` |
| 5. CLI | ✅ Pass | Ctrl+C item code-verified, visual part manual |
| 6. TUI | ✅ Code-verified; 👁 manual pass pending | all rendering/logic tests pass |
| 7. Action Trace | ✅ Pass with 2 checklist corrections | 20 variants (not 15); threads (not tokio) |
| 8. Integration | ✅ Pass after 1 fix | root `ARCHITECTURE.md` added; TUI steps manual |
| 9. Phase 1 Readiness | ✅ Pass after 1 fix | `knowledge::rebuild_index` stub wired |

**Sign-off:** `cargo build --workspace` ✅ zero errors/warnings ·
`cargo test --workspace` ✅ 55 passed, 0 failed · terminal restoration ✅ by
code path + tests (guard Drop, panic hook, signal restore, Ctrl+C key →
`Interrupted` → exit 4) — pending your visual confirmation in the manual pass
below. Phase 1 may begin subject to that manual pass.

Note on counts: the checklist's per-section subtotals (15/18/20/32/…) do not
match its own enumerated boxes (~330 bullets total). This report ticks by
subsection instead of trusting the stated 179.

---

## Section 1 — Build ✅

- [x] `cargo build --workspace`, `cargo check --workspace`, `cargo build --bin agent` — pass
- [x] `cargo build --release --bin agent` — pass; release binary **7.6 MB** (< 50 MB)
- [x] All 9 crates build individually (`-p agent-core` … `-p agent-cli`)
- [x] 🔴 HARD BLOCK clippy `-D warnings` — zero findings (also clean with `--all-targets`)
- [x] 🔴 HARD BLOCK `cargo fmt --check` — clean
- [x] 🔴 HARD BLOCK `cargo test --workspace` — **55 passed, 0 failed** (one audit test fixed, see Fixes)
- [x] `agent --version` → `agent 0.1.0`; `--help` exits 0
- [x] `Cargo.lock` tracked in git; `.agent/agent.db`, `scratchpad/`, `models/` gitignored; `.agent/config.toml` **not** ignored
- [x] 9 crates with `Cargo.toml` + `src/lib.rs` (`main.rs` for agent-cli); `resolver = "2"`; workspace deps pinned in root
- [ ] `cargo tree --duplicates` shows nothing — **transitive duplicates only** (base64 0.22/0.23 via reqwest/hyper-util; hashbrown 0.14/0.15 via rusqlite/lru). Not fixable within Phase 0 scope without dependency upgrades; recorded as a note.

## Section 2 — Database ✅ (2 corrections)

- [x] All 28 tables exist in a fresh sandbox DB (36 tables total incl. FTS5 shadow tables)
- [x] PRAGMAs on agent-opened connections: `journal_mode=wal`, `foreign_keys=1`,
      `page_size=8192` (fresh DB), `synchronous=1`, `temp_store=2`
      (asserted in `phase0_audit::schema_pragmas_fts_blobs_and_foreign_keys`;
      page_size/journal verified as file-persistent facts via Python)
- [x] Single `_schema_meta` row — **correction:** version is **2**, not checklist's 1
      (`SCHEMA_VERSION = 2` since sub-phase 0.7; v1→v2 migration path exists)
      — **superseded by sub-phase 1.1:** schema is now **3** (entity_type CHECK
      widened to all 15 `EntityType` strings; v2→v3 migration with FTS rebuild)
- [x] FK insert with nonexistent session fails on a fresh agent connection
- [x] FTS5: insert → MATCH hit → delete → empty, for `code_entities` and
      `project_memory` — **correction:** checklist query must join by `rowid`;
      `SELECT entity_id FROM code_entities_fts …` errors (no such column) on
      external-content FTS5, verified
- [x] All 8 named indices exist; 6 FTS sync triggers exist
- [x] 1,000 rows in one transaction: **39.4 ms** on file DB (< 100 ms); baseline
      recorded as a comment in `crates/agent-core/src/db/schema.sql`

## Section 3 — Config ✅ (2 fixes)

- [x] No config file → `agent --ci run "test"` exits 0 on defaults, stub message printed
- [x] `config init` creates valid TOML with all 9 sections (parse-verified with tomllib)
- [x] Every field has an explanatory comment — **fixed:** renderer now comments all 59 fields (80 comment lines)
- [x] Second `init` prompts on a TTY (code path in `config_init.rs`); non-TTY prints the designed CI-confirm error; `--force` overwrites and writes `.agent/config.toml.backup`
- [x] `config validate` right after init: exit 0, valid
- [x] Error matrix 7/7 (exit 1, field named): budget ordering, `ollama.host` URL,
      warn/critical ordering, `embedding_dimensions=1000`, unknown ecosystem,
      `mcp.transport="grpc"`, `orient_max_turns=0`
- [x] Warnings 2/2 (exit 0): `supply_chain_audit=false` (also warned on `run`),
      `mcp.bind_address="0.0.0.0"`
- [x] `config show` prints all fields with `# source:` annotations
- [x] `AGENT_OLLAMA_HOST=http://test:11435` shows env value + `environment variable AGENT_OLLAMA_HOST` annotation; unset restores
- [x] `config validate` exit 0 valid / 1 invalid — **fixed:** `--json` flag added;
      `--json` emits `{"valid":…,"errors":[…],"warnings":[…]}`; `--ci` also emits JSON.
      Human text (`✓ Configuration is valid`) is the TTY path; non-TTY is auto-CI JSON by design

## Section 4 — Types ✅ (3 corrections, test gap-fill)

- [x] Enum string round-trips for the full §4.1 matrix (test extended) —
      **correction:** `EsceLayer` serializes as `C`/`D`/`E`/`N` (matches the DB
      CHECK constraint), not `CODE`/`ENVIRONMENT`/…
- [x] Ordering: `Phase`, `BudgetState`, `Severity`, `TaskComplexity` chains — existing tests
- [x] `Language::from_extension` for every listed extension incl. unknown → `Unknown` (test extended: ts/jsx/c/cpp/hh/yaml/html/css/sass/less/xyz)
- [x] `ChangeType` conventional prefixes — **correction:** values include the
      trailing colon (`"fix:"`, `"chore(migration):"`) because the method returns
      a *prefix*; test now also covers Refactor/Test
- [x] JSON round-trips with equality: `TDGNode`, `CompletionEvidence`,
      `ImpossibilityDeclaration`, `ActionTrace` (+ `ToolCall`/`ToolResult`)
- [x] All 15 `AgentError` variants construct and display (new test)
- [x] `todo!()` count: **0** in `crates/` — **correction:** expected range 25–40 is
      obsolete; the workspace lint denies `todo` outright

## Section 5 — CLI ✅

- [x] `--help` for root/run/session/session-list/config/index contains every named flag/subcommand
- [x] Exit codes: run 0 · unknown command 2 · conflicting args 2 · `--ci` without task 1 with specific message
- [x] Ctrl+C → exit 4: code-verified two paths (crossterm Ctrl+C key → `Interrupted`;
      signal handler → restore + `exit(4)`); 👁 confirm in manual pass
- [x] Project root: works at root and from `src\` subdir; non-git dir exits 1 with "No git repository found…"
- [x] `run` stub: config loaded, session row written `COMPLETED`, `SESSION_START`/`SESSION_END` traced
- [x] `session list`: newest first; `--status` filter works; empty DB prints `[]` JSON non-TTY
      (human "No sessions found…" text is TTY-only at `session_list.rs:115`)
- [x] `config init`/`validate` fully functional (see §3)
- [x] `index status`: empty-index message verbatim, exit 0
- [x] Global flags on all commands; `--ci` plain output; `--no-color` accepted (no ESC in output);
      `CI=true` auto-detected
- [x] `completions bash` (38 KB, `_agent()`) and `zsh` (`#compdef agent`); hidden from `--help`

## Section 6 — TUI ✅ code-verified / 👁 manual pass pending

Automated (`cargo test -p agent-cli`, 12 tests) + code audit:

- [x] 5 regions via layout constants (title 1 / phase 3 / status 1 / main 70-30 / footer 1); min 60×20
- [x] Phase bar states: ORIENT ✓ "5 turns", PLAN ✓ "3 turns", EXECUTE Braille spinner "7/15", VERIFY ○ pending; spinner advances every 100 ms tick (test)
- [x] Budget widget: 18,500 / 35,000 (52.9%), green Nominal, warn/critical thresholds labeled; gauge color changes Nominal→Warning (test)
- [x] Log panel: exactly 20 placeholder entries, HH:MM:SS + color tag + message, newest at bottom; ↑/↓ scroll, PgUp/PgDn half-page, Home/End, mouse wheel (tests + `events.rs`)
- [x] Info panel: budget gauge, task overview with TDG bar (3/8), tier models + sparkline
- [x] Help popup: `?` opens centered popup with title "Help" (test), any key closes
- [x] Degraded mode at 59 cols: "Terminal too small. Please resize to at least 60×20. Current: 59×20." (test)
- [x] Restoration: `TerminalGuard` Drop + explicit restore + panic hook + signal
      `emergency_restore`; mouse capture enabled so wheel works; cursor hidden in TUI, shown after
- [ ] 👁 **Manual pass (yours):** `agent run "test task"` at 80×24 and 59×20; verify spinner
      animates; scroll keys/mouse; `?` popup open/close cleanliness; `q` exit; Ctrl+C exit and
      shell sanity (echo, scrollback, cursor); double Ctrl+C

## Section 7 — Action Trace ✅ (2 corrections)

- [x] All **20** `TraceEvent` variants (checklist said 15) instantiated and recorded
      on in-memory DB (`all_event_categories_record`)
- [x] Bookends: sandbox run trace = `SESSION_START` → `SESSION_END`, payloads valid JSON
- [x] Evidence hash: stable for identical output, changes with 1-char change, SHA-256 hex (64 chars, `row.rs`)
- [x] Large output: >10 KiB (`MAX_TOOL_OUTPUT_BYTES = 10*1024`) → 500-char preview in
      `action_trace`, full content in `trace_payloads`, hash over full content (test)
- [x] Channels: `PhaseTransition` → `[PHASE]` entry; SIM Pass → `verbose_only=true`;
      non-Pass → `verbose_only=false` (tests)
- [x] Batching: 100 records < 600 ms (audit test); `flush()` on CI and TUI shutdown paths
- [x] Concurrency: 10 concurrent writers → exactly 10 rows, sequence numbers 1..=10 unique
      — **correction:** exercised with OS threads; `Tracer` is synchronous (Mutex),
      `tokio::spawn` wording doesn't apply
- [x] `RUST_LOG=debug`: diagnostics on stderr only, stdout carries only the stub line
      (interactive half folds into the §6 manual pass)
- [x] PEVG: hand-calculated example matches `F / max(1, 2B + 0.5CT + 1)` (audit + unit tests)

## Section 8 — Integration ✅ (1 fix)

- [x] 14-step flow verified in sandbox (steps 1–7, 11–14 automated; 8–10/12 are the
      TUI's, covered by §6 tests + manual pass)
- [x] Read-only DB → exit 1 `Database error: … attempt to write a readonly database` (no panic)
- [x] Invalid TOML → exit 1 `Configuration error: … TOML parse error at line 1, column 6` (no panic)
- [x] Enum↔DB consistency: stored `action_type`/`phase`/`status` strings all within allowed sets (schema CHECKs + `db_strings_match_schema` test)
- [x] `cargo doc --workspace --no-deps`: exit 0, **zero warnings**
- [x] Root `ARCHITECTURE.md` — **fixed:** added with crate dependency graph

## Section 9 — Phase 1 Readiness ✅ (1 fix)

- [x] `code_entities` INSERT/FTS MATCH/DELETE cleanup on sandbox DB
- [x] `entity_edges` FK fails for bad `from_entity_id` and bad `to_entity_id`; valid edge inserts
- [x] `entity_embeddings` BLOBs round-trip at 3072 B (768×f32) and 1536 B (384×f32)
- [x] Grammar↔Language: all 13 tree-sitter grammars in root `Cargo.toml`
      (rust, python, typescript, javascript, go, java, c, cpp, ruby + toml, json,
      yaml, sql) have `Language` variants + `from_extension` mappings (tests);
      §9.4's nine are a subset
- [x] `.agent/search_index/` + `.agent/models/` constants exported by `knowledge`
      (`SEARCH_INDEX_REL_PATH`, `MODELS_REL_PATH`); dirs created by runs; gitignored
- [x] `ignore` walk test passes: `.git/` and gitignored `target/` excluded, files found;
      repo walk yields 345 non-ignored files (≥10)
- [x] `knowledge::rebuild_index` stub — **fixed:** typed `RebuildOptions`/`IndexStats`,
      returns not-yet-implemented error naming Phase 1.12 (no `todo!()`); CLI `index rebuild`
      calls it, prints the Phase-1 message, exit 0; Phase 1.12 swaps the body only

## Fixes applied during validation

1. `crates/agent-core/tests/phase0_audit.rs` — FTS update assertion updated *all*
   indexed columns (name/qualified_name/signature); previously only `name` changed,
   so the old term legitimately still matched. (HARD BLOCK test failure)
2. `crates/agent-cli/src/commands/config.rs` — added `config validate --json`.
3. `crates/agent-core/src/config/init_render.rs` — explanatory comment above every field.
4. `crates/agent-core/src/types/tests/{primitives,planning}.rs` — gap-fill tests
   (extensions, prefixes, enum matrix, `ActionTrace` round-trip, all `AgentError` variants).
5. `crates/knowledge/src/lib.rs` + `crates/agent-cli/src/commands/index.rs` —
   `rebuild_index` stub + wiring (+ stub test).
6. `ARCHITECTURE.md` (new), `crates/agent-core/src/db/schema.sql` (perf baseline comment).

## Checklist corrections recorded

Schema version 2 (not 1) · FTS queries join by `rowid` · ESCE letters C/D/E/N ·
conventional prefixes carry `:` · `todo!()` count is 0 by lint design ·
`TraceEvent` has 20 variants · trace concurrency is threads, not tokio ·
text-mode CLI messages (validate valid, empty session list, init prompt) are
TTY paths — non-TTY is auto-CI JSON by design · stated box subtotals don't
match the enumerated lists · `cargo tree --duplicates` transitive-only note.

## Remaining manual pass (blocks nothing else)

Run `agent run "test task"` in a real terminal (≥80×24, then resize to 59×20):
verify §6 visual items (regions, spinning Braille, scroll keys + mouse wheel,
help popup, degraded message, resize restore) and §5.2/§6.8 (Ctrl+C → exit 4
with shell fully restored, `q` clean exit, double Ctrl+C). Tick §6 here when done.
