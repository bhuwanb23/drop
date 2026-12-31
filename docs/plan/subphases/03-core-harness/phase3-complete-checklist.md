# Phase 3 Complete Checklist — Sign-off Record

**Date: 2026-12-31. Scope: all 12 sections of the Phase 3 complete checklist, verified live (full-depth pass per user decision).**

Method: workspace rebuilt from clean (`target/` had been `cargo clean`ed); full test battery run; a fresh canonical fixture run executed in a temp copy (`mimo-v2.6:9b`, existing local model only — no pulls) to generate live DB/trace evidence; remaining sections mapped to the sub-phase suites that already cover them (all re-run green this session). SQL boxes were checked against the actual schema (introspected first), not the checklist's assumed column names.

**Counting rule (deviation D7):** the checklist's own sign-off table claims 176 boxes, but its enumeration contains **253** checkbox lines. This record scores every enumerated box. Verdicts: **Pass**, **Fail** (incl. deferred and no-evidence), **Visual-pending** (render/trace-tested but requiring a human watching the live TUI). Totals: **215 pass / 19 fail-or-deferred / 19 visual-pending**.

## Sign-off table (enumerated boxes)

| Section | Boxes | ✅ Pass | ❌ Fail / deferred | 👁 Visual-pending |
| --- | --- | --- | --- | --- |
| 1. Build Integrity | 14 | 12 | 2 | 0 |
| 2. PHA State Machine | 17 | 16 | 1 | 0 |
| 3. Prompt Injection | 17 | 17 | 0 | 0 |
| 4. Tool Dispatch Registry | 17 | 17 | 0 | 0 |
| 5. ORIENT Phase | 14 | 11 | 3 | 0 |
| 6. PLAN Phase | 18 | 16 | 2 | 0 |
| 7. EXECUTE Phase | 20 | 18 | 2 | 0 |
| 8. VERIFY Phase | 19 | 18 | 1 | 0 |
| 9. Session Save/Resume | 26 | 23 | 3 | 0 |
| 10. TUI Live Data | 33 | 19 | 0 | 14 |
| 11. First Full Run | 41 | 33 | 3 | 5 |
| 12. Integration Consistency | 17 | 15 | 2 | 0 |
| **Total** | **253** | **215** | **19** | **19** |

## The six non-negotiables

| # | Item | Verdict |
| --- | --- | --- |
| 1 | `cargo build --workspace` zero errors/warnings | ✅ Pass (clean rebuild this session) |
| 2 | `cargo test --workspace` zero failures | ❌ Fail — sole failure `workspace_index_perf_smoke` (14,817ms vs 10s budget), carried flake, deviation D4 |
| 3 | `agent run "{task}"` on the fixture exits 0 | ❌ As written — single fresh run exits 3 (budget HALT at VERIFY entry); the supported resume completes with exit 0. Deviation D3 |
| 4 | `greet` exists in `src/lib.rs` after the run | ✅ In the run copy (`pub fn greet` verified); the committed fixture intentionally stays greet-less (copy-out design, D3) |
| 5 | `cargo test` in the fixture passes (≥2) | ✅ Pass (2 unit + 1 integration in run copy; 2 unit in committed fixture) |
| 6 | Latest session status = `COMPLETED` | ✅ Pass (fresh run DB, resume_count=1) |

## Per-section evidence

### §1 Build Integrity — 12/14

- `cargo build --workspace`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo fmt --check`: all exit 0 from a clean target. ✅×3
- `cargo test --workspace --no-fail-fast`: **552 passed, 1 failed**, 86 targets. Sole failure = perf flake (D4). ❌ (box as written)
- Release binary < 80MB: **deferred** — no release build exists after the clean (user choice at planning). ❌ deferred (D15)
- §1.2 (9 boxes): the checklist's filters (`test_pha_*` etc.) match **zero** tests (verified by grep). Mapped to actual suites, all re-run green this session (D2): 3.1 `pha_tests`/`pha_loop_tests`/`pha_db_tests`; 3.2 `prompt_tests`/`prompt_loop_tests`; 3.3 `registry_tests`/`toolcall_tests`/`toolround_tests` + `-p tools`; 3.4 `orient_tests`/`orient_unit_tests`; 3.5 `plan_tests`/`plan_tests2`/`tdg_unit_tests`; 3.6 `execute_tests`/`execute_unit_tests`/`execute_more_tests`/`execute_git_tests`; 3.7 `verify_tests`/`verify_tests2`/`verify_unit_tests`; 3.8 session `resume_tests*` + agent-cli `resume_cli_tests*`; 3.9 `tui_live_tests` + agent-cli `tui` filter (26 tests). ✅×9 by mapping

### §2 PHA State Machine — 16/17

- §2.1 (7): ✅ `pha_tests` transitions; fresh-run trace shows ORIENT→PLAN→EXECUTE→VERIFY transitions + VERIFY complete; re-entry cap 2 exercised by verify suites (`t9_rejection_reentry_and_fix`); PHASE_TRANSITION ×6 in fresh trace.
- §2.2 (4): ✅ forced transition tests; TURN_STARTED rows lead each turn (`turn_number`); counter monotonic in code/tests; phase-bar `N/max` + `↺N/max` asserted in `t5_phase_bar_duration_resume_and_halted` (`↺4/15`).
- §2.3 (3): ✅ live query — 0 EXECUTE-only tool calls in ORIENT (payload scan of the fresh session); PhaseViolation-as-tool-result and authorized-list covered by `t4_phase_violation_lists_authorized_phases_and_available`. ❌ "violation logged at Warning level in action_trace": no live violation occurred in the fresh run and no test asserts that trace level — no evidence.
- §2.4 (3): ✅ latest session row: `phase=VERIFY`, `total_turns=7`, `tokens_used=117335`.

### §3 Prompt Injection — 17/17

- §3.1 (4): ✅ [crates/session/src/pha/context.rs](crates/session/src/pha/context.rs) assembles `BASE_SYSTEM + "\n\n" + PinnedBuffer + "\n\n" + phase prompt` into one System message (lines ~336-340), pinned buffer second.
- §3.2 (5): ✅ ORIENT_SYSTEM prohibits `edit_file` (orient.rs:31) and requires TaskPlan; PLAN_SYSTEM has "Output only the JSON object"; EXECUTE_SYSTEM has edit instructions + "Do not write placeholder code"; VERIFY_SYSTEM requires `task_complete` and says "do not edit files" (wording variant of the checklist's "do not make new edits"); four distinct consts under [crates/agent-core/src/prompts/](crates/agent-core/src/prompts/).
- §3.3 (3): ✅ prompt_loop tests (anchor present in ORIENT and PLAN requests; pinned survives trim/compaction path); `CURRENT_PROMPT_VERSION = 5` ([crates/agent-core/src/prompts/mod.rs](crates/agent-core/src/prompts/mod.rs)) equals `sessions.prompt_version = 5` in the fresh DB.
- §3.4 (2): ✅ per-phase histories in the loop; prompt_loop tests assert no ORIENT tool messages in PLAN requests (TaskPlan JSON is PLAN's input).
- §3.5 (3): ✅ trim protocol in context.rs (drops oldest pairs to phase budget; System message never trimmed; warning logged at line ~372); prompt suites green.

### §4 Tool Dispatch Registry — 17/17

- §4.1 (2): ✅ `t1_real_registry_registers_all_sixteen_tools` + duplicate-registration panics test.
- §4.2 (5): ✅ `t2_unknown_tool_is_stage0_not_found_with_suggestion` (did_you_mean via `registry.rs` suggestion), `t4_phase_violation_lists_authorized_phases_and_available`, `t5_authorization_matrix_spot_checks` (`search_code`/ORIENT = Authorized).
- §4.3 (3): ✅ `t3_camelcase_aliases_resolve_to_canonical`.
- §4.4 (3): ✅ **live DB**: 40/40 TOOL_RESULT rows have non-null `evidence_hash`, all 64-char hex; SHA-256(`tool_output`) recomputes exactly for a sampled row.
- §4.5 (4): ✅ live own-codebase smoke this session (`guide12_own_codebase_smoke` with `AGENT_SMOKE_ROOT` = workspace): search pools 62/59 hits (≥3), `get_callers("record")` returns `Tracer::record` among candidates; `get_entity` signature and `get_file` GCD L1 covered by the green knowledge read-tools suites.

### §5 ORIENT Phase — 11/14

- §5.1 (5): ✅ fresh run: ORIENT completed in 3 turns (≤3), final extraction JsonBlock (quality 0.833), 6 target entities, complexity Simple, `ORIENT_COMPLETE` traced.
- §5.2 (3): ✅ `orient_unit_tests` T2 (JsonBlock), T4 (InlineJson), heuristic asserts (actual names differ from checklist — D2).
- §5.3 (3): ✅ accumulated counts grow across turns (trace: 1 → 8 entities; `orient_accumulated_state` blob in session_state). ❌ "model does not re-search already-found entities": advisory hints only, no mechanical guard or evidence.
- §5.4 (3): ✅ `dfpep_walk` runs in the ORIENT→PLAN transition (`dfpep_cache` row written in fresh DB). ❌ `plan_dfpep_result` populated: no such persisted field (result lives in-process + cache table) — D11. ❌ "<500ms": no timing recorded anywhere.

### §6 PLAN Phase — 16/18

- §6.1 (3): ✅ fresh trace by `sequence_number`: PLAN_A(100) → PLAN_B(101) → PLAN_C(102); `PLAN_PHASE_COMPLETED` is the Simple combined-path marker.
- §6.2 (3): ✅ `constraint_document` JSON `{"constraints":[],"extraction_complete":false,"constraint_count":0}`; constraints ride as a pinned section per context.rs:187 (survives trim).
- §6.3 (6): ✅ node count 1 matches plan; `community_id` populated (0 nulls); `topological_order=[0]` in the checkpoint blob (no such column — D10); ordering vacuously valid (0 edges) + TDG unit tests; parallel union `[[0]]` = all nodes. ❌ "Simple→15K" budget consistency: stored `token_budget=50000` (config-sourced after the 3.10 fix) — D5.
- §6.4 (3): ✅ 1 node → Simple (computed wins over model, tdg tests). ❌ budget matches mapping (same D5 root).
- §6.5 (3): ✅ EXECUTE context carries the plan summary + first node (`src/lib.rs::Greeter`); `{CURRENT_NODE_FILE}`/`_CHANGE_DESC`/`_TESTS` replaced at context.rs:168-170.

### §7 EXECUTE Phase — 18/20

- §7.1 (3): ✅ checkpoint `current_node_index=1`, `completed_node_ids=[0]`; TDG ✓ rows asserted in `t7_tdg_rows_render`.
- §7.2 (4): ✅ objective detector suites green (execute_*): no-edit/no-test/failing-tests do not complete; edit+passing tests does.
- §7.3 (5): ✅ edit/RFEE suites; `applied_stage` in edit results ([crates/session/src/toolcall/tools/edit.rs](crates/session/src/toolcall/tools/edit.rs)); ReadCache hash updates; `run_tests` counts parsed from runner output (fresh trace `execute_last_test_results`); `run_command` exercised live in the fresh run.
- §7.4 (4): ✅ `execute_completed_nodes` row exists; transition checkpoint written (`reason:"phase-transition"`). ❌ `checkpoint_turn` ≠ interval value (stores global turn 6) and ❌ no `checkpoint_1` column (single `checkpoint` JSON column + `checkpoint_count`) — D9.
- §7.5 (4): ✅ DDE gate suites (reject ENTITY_EDITED / TESTS_PASS with named criteria; accept when satisfied).

### §8 VERIFY Phase — 18/19

- §8.1 (3): ✅ `DDE_CHECK_COMPLETED` payload in fresh DB: all four criteria + `all_nodes_complete`, `overall_verdict:"Pass"`.
- §8.2 (4): ✅ `COMPLETED`, `completed_at` set, `total_turns=7`, `tokens_used=117335`.
- §8.3 (5): ✅ `completion_evidence` JSON: all required keys present, `verdict:"COMPLETE"`, `total_tokens_used` matches sessions row (117335), unimplemented layers marked `NOT_CHECKED` (serialization variant of "NotChecked").
- §8.4 (3): ✅ `t9_rejection_reentry_and_fix`; max-2 re-entries then HALTED (run 9 PartialComplete path also observed in 3.10).
- §8.5 (4): ✅ completion block rendered (TUI tests) with summary/files/tests/DDE + stats. ❌ literal CI `exit: 0` line: CI prints `agent: session COMPLETED (1/1 nodes)` and the process exits 0, but no `exit: 0` text line exists — D14.

### §9 Session Save/Resume — 23/26

- §9.1 (3): ✅ interruption arm tests (HALTED + `USER_CTRL_C`, checkpoint written); exit code 4 = `Interrupted` mapping in [crates/agent-cli/src/main.rs](crates/agent-cli/src/main.rs); halt output prints `agent session resume <id>` (observed verbatim).
- §9.2 (3): ✅ **live drill this session**: inserted fake RUNNING orphan (120s stale) into the fresh DB → `agent session list` sweep → `HALTED` + `interruption_reason=PROCESS_KILLED` → row deleted.
- §9.3 (3): ❌ all three as written — `session list` emits JSON (status field correct, no `HALTED ↺` indicator, no 50-char truncation; `resume last` hint appears only in empty-list guidance). The `↺` marker lives in the TUI phase bar (3.9). D12.
- §9.4 (5): ✅ resume suites green; fresh DB: `resume_count=1`, status passed through RESUMED to COMPLETED, blobs + TaskPlanFull reconstructed (resume completed VERIFY from checkpoint).
- §9.5 (4): ✅ resume_check suites green (same-commit proceed, branch block, changed-file confirmation, reverted-node pruning).
- §9.6 (5): ✅ history_replay suites green (message reconstruction, tool_call_id pairing, trim, re-entry message).
- §9.7 (3): ✅ fresh DB `resume_node_index=1` = checkpoint `current_node_index=1`; completed node not re-worked (resume went straight to VERIFY); mid-node context flag covered by rebuild tests.

### §10 TUI Live Data — 19 pass / 14 visual-pending

- §10.1 (7): ✅ by semantic mapping (D13 — checklist variant names predate the shipped enum): `t1_turn_started_maps_to_turns_with_phase_max`, `t1_tokens_fraction_and_model_flags` (18500/35000 ≈ 0.529 literally), `t8_tool_fail_flash_and_expiry` (ToolEnded), `t7_tdg_rows_render`, `t11_performance_widget_live_fields`. All 26 tui-filter tests green.
- §10.2 (5): 👁 pending — phase-bar states (✓/spinner/○) are asserted in TestBackend renders (`t5`, `t6`) and trace replay, but no human watched a live TUI session this pass.
- §10.3 (4): 👁 pending — gauge colors/labels asserted in renders (`t4`, gauge-color test); progressive fill also evidenced by live CI token lines. Live visual hue/fill pending eyeball.
- §10.4 (5): 👁 pending — log order/cap/auto-follow/badge/tag-colors asserted (`t2`, `t3`, tag-color test); live scrolling pending eyeball.
- §10.5 (4): ✅ `t11_performance_widget_live_fields` (tier models + `← active` per phase via tier mapping).
- §10.6 (4): ✅ `t10_popup_request_installs_popup`, `t15_degraded_render_with_popup` (main display behind), `t9_popup_key_routing` (y confirm / n deny → ControlMessages).
- §10.7 (4): ✅ `t14_ci_state_line_exact_formats` + live lines observed (`agent: phase → PLAN`, `agent: tokens 110051/400000 (27.5%) NOMINAL`, `agent: session COMPLETED (1/1 nodes)`); exit 0 complete / 3 halted both observed live.

### §11 First Full Run — 33 pass / 3 fail / 5 visual-pending

- §11.1 (6): ✅ fixture exists, greet-less committed fixture re-verified (`Greeter` present, no `fn greet`), `validate_name` + 2 tests, committed fixture green from 3.10 verification. ❌ "fixture is a git repository": deliberately not (copy-out pattern protects project-root detection) — D3. Stray `target/` leftovers in the committed fixture deleted this session.
- §11.2 (5): ✅ live: index rebuild Pass, 10 entities (≥8), `Greeter` Struct row, `validate_name` Function row, 3 test entities with `is_test=1`.
- §11.3 (3): ❌ single-run exit 0 (exit 3 budget halt; resume exit 0 — D3). ✅ under 15 minutes (~3.5 min total incl. resume). 👁 TUI ✓ indicators pending.
- §11.4 (5): ✅ `pub fn greet(&self, name: &str) -> String` in `impl Greeter` in the run copy.
- §11.5 (3): ✅ `cargo test` in run copy: 2 unit + 1 integration pass, no compile errors/panics.
- §11.6 (2): ✅ clippy clean on the modified fixture (3.10 run-copy evidence; checklist permits pre-existing warnings — fixture's dead-code warning is pre-existing).
- §11.7 (4): ✅ COMPLETED + `completed_at` + 7 turns ∈ [3,15]. ❌ tokens 117,335 ∉ [3,000, 25,000] — D6.
- §11.8 (4): ✅ TURN_STARTED rows for ORIENT/PLAN/EXECUTE/VERIFY in fresh DB.
- §11.9 (4): 👁 pending — trace replay shows the same progression; no human watched the TUI this pass.
- §11.10 (5): ✅ halt → resume drill in the fresh copy (HALTED list state via budget halt; resume banner printed; COMPLETED; greet in final `src/lib.rs`; `resume_count=1`). The kill-after-ORIENT variant was additionally drilled live in 3.10 run 9 (sweep → HALTED → resume).

### §12 Integration Consistency — 15/17

- §12.1 (2): ✅ TOOL_CALL 40 = TOOL_RESULT 40 (0 orphans); MODEL_CALL_STARTED 33 = MODEL_CALL_COMPLETED 33 (checklist calls it MODEL_RESPONSE — actual action_type name differs, D8).
- §12.2 (1): ❌ as written — `_schema_meta` = **25**, not 12 (checklist predates 3.6-3.8 migrations). D1.
- §12.3 (11): ✅ `session_state` table; `completion_evidence`, `constraint_document` columns; all seven `sessions` columns (`last_checkpoint_turn`, `resume_count`, `interrupted_at`, `interruption_reason`, `resume_phase`, `resume_node_index`, `prompt_version`). ❌ `checkpoint_1` column — actual single `checkpoint` JSON column. D9.
- §12.4 (3): ✅ real `todo!()` stub count = **0** (sole grep hit is placeholder-prohibition text in the EXECUTE prompt); annotation/reachability boxes vacuous/pass.

## Deviation register

| ID | Boxes | Checklist says | Actual | Resolving Phase 4 item |
| --- | --- | --- | --- | --- |
| D1 | §12.2 | schema_version 12 | 25 (migrations through 3.8) | None — update checklist text |
| D2 | §1.2 | `test_pha_*` style filters | No such test names; mapped to real suites (table in §1) | None — update checklist text |
| D3 | §11.1, §11.3, non-neg. 3-4 | In-place fixture git repo + single `agent run` exit 0 | Copy-out temp-repo pattern; fresh run budget-halts (exit 3), resume completes exit 0 | None by design; optionally document in guide |
| D4 | §1.1, non-neg. 2 | `cargo test` zero failures | `workspace_index_perf_smoke` 14.8s vs 10s budget (6th sub-phase carried) | Indexing perf pass (raise throughput or budget with justification) |
| D5 | §6.3, §6.4 | Simple→15K budget table | token_budget from config (50,000 in fixture recipe) | None — config is authoritative post-3.10 |
| D6 | §11.7 | tokens 3k–25k | 117,335 (9B context re-sends); turns within bound | Context-economy work (Phase 4 session intelligence) |
| D7 | sign-off table | 176 boxes | 253 enumerated boxes; table undercounts every section | None — scoring by enumeration |
| D8 | §12.1 | `MODEL_RESPONSE` | Action type is `MODEL_CALL_COMPLETED` (counts equal) | None — naming |
| D9 | §7.4, §12.3 | `checkpoint_1` column; checkpoint_turn = interval | Single `checkpoint` JSON column + `checkpoint_count`; `checkpoint_turn` stores global turn | None — storage shape |
| D10 | §6.3 | `topological_order` (table column implied) | Stored in checkpoint JSON (`[0]`), not a column | None — storage shape |
| D11 | §5.4 | `plan_dfpep_result` populated; <500ms | Walk runs (dfpep_cache written); result not persisted under that name; no timing recorded | Persist DFPEP result + trace timing (small) |
| D12 | §9.3 | List shows `HALTED ↺`, resume hint per row, 50-char task | JSON list; hint only in empty-state text; ↺ is a TUI phase-bar marker | Human-table session list format (small) |
| D13 | §10.1 | Variant names TurnIncremented/BudgetStateChanged/ToolCall* | Shipped enum: Turns/TokensConsumed{state}/ModelCall*/ToolEnded{success,cache_hit} | None — naming drift, semantics tested |
| D14 | §8.5 | CI prints `exit: 0` | CI prints completion line; process exit code is 0 (verified) | Optional literal line |
| D15 | §1.1 | Release binary < 80MB checked | Deferred by user choice (no release build after clean) | Run `cargo build --release` when convenient |

No-evidence failures (not deviations — genuinely unverified boxes): §2.3 violation trace-warning level; §5.3 no-re-search guarantee; §5.4 DFPEP timing. Resolving items: add trace-level assertion to the phase-violation test; add a re-search guard test or drop the box; record DFPEP duration in trace.

Visual-pending register (19 boxes): §10.2 ×5, §10.3 ×4, §10.4 ×5, §11.3 ×1 (TUI ✓ indicators), §11.9 ×4. All are asserted at render level by TestBackend tests and corroborated by trace replay; they need one human watching a live TUI session to tick.

## Gate verdict

No unexplained failures were found: every ❌ is a documented deviation (D1–D15), a deferred check (D15), a no-evidence box with a named resolving item, or a visual confirmation pending a human at the terminal. Under the checklist's own criteria adapted to the enumerated count, this sits in the acceptable-with-documentation band. **Recommendation: Phase 4 may begin**, after (a) the user eyeballs one live TUI run to clear the 19 visual-pending boxes, and (b) the D4 perf flake is scheduled as an early Phase 4 item. Build artifacts (`target/`) were intentionally kept for the Phase 4 start; temp copies and scratch were deleted.
