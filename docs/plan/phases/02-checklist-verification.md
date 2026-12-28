# Phase 2 Checklist Verification — Sign-off (2026-12-28)

Verification of the 124-box Phase 2 completion checklist (Sections 1–10) against the tree as of sub-phase 2.7 gates, executed token-lean (scratch-redirected output, mapped test equivalents, live checks against the local Ollama). Per the agreed scope: live-verifiable boxes were run for real; boxes requiring the Phase 3 turn loop are scored **Deferred** with their resolving sub-phase; boxes for Phase 2 features that do not exist as built are scored **Gap**.

## Checklist arithmetic (read first)

The checklist text claims 124 boxes (its sign-off table sums to 124), but counting the checkbox items as written gives **188 boxes** (Section 1: 12, 2: 22, 3: 18, 4: 23, 5: 22, 6: 21, 7: 21, 8: 10, 9: 24, 10: 15). Three Section 8.2 VRAM-band boxes are conditional (only the 5–9 GB band applies to this machine), so the applicable denominator is **185**.

**Result: Pass 104 · Fail 18 · Deferred 56 · Gap 7** (104 + 18 + 56 + 7 = 185).

- Literal score: 104/185 applicable boxes.
- Adjusted score excluding design-deferred (turn-loop/TUI) boxes: 104/129 (81%).
- The checklist's "124/124 → Phase 3 begins" bar is unreachable as written: 56 boxes are Phase 3 harness behavior by construction (the Phase 2 gate note in [02-ollama-client.md](02-ollama-client.md) already states end-to-end bullets are exercised when the Phase 3 harness drives real turns). Phase 3 sub-phase 3.10 ("first full run") is where those boxes close.

## Environment notes (affects several boxes)

- Ollama was **not running** at verification start (user believed it was). `ollama list` autostarted the Windows app; server 0.40.24 then served all live checks. No daemon stop/restart was performed by the verifier; refused-path checks used `AGENT_OLLAMA_HOST=http://127.0.0.1:11999`.
- Pulled models on this machine: mimo-v2.6:9b, minimax-m3.1-flash:cloud, ornith-1.5:9b, llama3.2:1b, gemini-3-flash-preview:latest, gemma4:31b-cloud, glm-5.1:cloud. **No qwen2.5-coder and no nomic-embed-text** — tier assignment therefore ran the size-ordered fallback (quality Degraded, usable), and embeddings ran the fastembed fallback natively (which made Section 7.6 live-verifiable without removing anything).
- Hardware: NVIDIA GPU, 8.0 GB VRAM, 31.5 GB system RAM.
- All live runs used a scratch temp repo (`git init` + `.agent/`), never the real config or models directory. SQL via python `sqlite3` (no `sqlite3` CLI on PATH).

## The five non-negotiables

- Build zero errors/warnings — **Pass** (`cargo build --workspace` exit 0, 0 warnings; clippy `-D warnings` exit 0; `cargo fmt --check` exit 0).
- `cargo test --workspace` zero failures — **Pass** (401 passed).
- `agent run "hello"` reaches Ollama with a streamed reply in the TUI — **Deferred** (run completes exit 0 and constructs LLMClient/Dispatcher, but drives no turn until 3.6; streaming/TUI display → 3.6/3.9. Component-level streaming is test-verified: `llm_retry_tests::g10_token_forwarding_grouped_before_done`).
- `search_code` tool call round-trip in the TUI — **Deferred** (ORIENT tools → 3.4; dispatcher component verified by `toolcall_tests::g01_basic_tool_call_round_trip`).
- Session tier columns non-empty — **FAIL** (see Defects: all three columns are the literal `"unset"` after a completed live run).

## Section results

### Section 1 — Build integrity: 7 Pass, 5 Fail (12 boxes)

- Pass: build, clippy, fmt, workspace tests (401), release binary 52 MB (< 70 MB), `ollama-rs = "0.2"` pinned, no duplicate versions of any Phase 2 crate in `cargo tree --duplicates` (duplicates exist only among unrelated transitives, e.g. base64).
- Fail (checklist-text version deltas; crates are exact-pinned, just newer majors chosen in 2.5/2.6): `schemars` is `"1"` not `"0.8"`; `jsonschema` is `"0.40"` not `"0.17"`; `fastembed` is `"4"` (4.9.1) not `"3"`; `ordered-float` is absent from the tree entirely (fastembed 4 does not pull it); `aligned-vec` is 0.6.4 transitive via rav1e, not a pinned direct `"0.5"`. No downgrade performed — recorded as intentional deltas.

### Section 2 — Ollama health check: 20 Pass, 2 Fail (22 boxes)

- 2.1 all Pass: live `check-ollama` exit 0, "Status: ✓ reachable", version 0.40.24 shown, Available Models lists all 7 pulled models, and the `OLLAMA_HEALTH_CHECK` action-trace payload contains `reachable`, `version`, `model_count` (verified by SQL after a scratch run).
- 2.2 Pass: exact host URL in the message (`http://127.0.0.1:11999`), `ollama serve` fix hint, exit code 1, specific (not generic) message, `Failure: ConnectionRefused` classification. Fail ×2 (timing): refused check-ollama took **2355 ms** in the debug build vs the <100 ms / <200 ms boxes (daemon-stop variant was substituted with the refused-port equivalent; hardware probes and dual-endpoint handling dominate the latency — healthy-path total is ~0.9 s).
- 2.3 all Pass: version non-empty, `models` = all 7 from `ollama list`, `embedding_models` correctly empty (none pulled), `generative_models` = 7, `capability = NoEmbedding` (not `Unavailable`).
- 2.4 all Pass: all five sections present with content (even in the refused output), `--json` parses with keys incl. `reachable`/`version`/`models`, exit 0 reachable / exit 1 refused.

### Section 3 — Tier auto-detection: 14 Pass, 4 Fail (18 boxes)

- 3.1 Pass: hardware probes ran (NVIDIA VRAM 8.0 GB shown, healthy check ~0.9 s). Fail ×2 (schema delta): the `TIER_ASSIGNMENT` payload has no `hardware_profile` object and no `primary_inference_device` enum — it carries flat `device` ("NVIDIA GPU"), `device_vram_mb`, `system_ram_mb`, `gpu_name`, `detection_method`, and `quality` (the checklist's `tier_quality`). Equivalent data, different names.
- 3.2 all Pass (with fallback note): all three tiers non-empty and drawn from `generative_models`; `quality = Degraded` (not Unusable), `usable = true`. No qwen models are pulled, so assignment used the documented size-ordered fallback ("preferred models not pulled") rather than the family preference list — Tier 1 = gemini-3-flash-preview:latest, Tier 2 = llama3.2:1b, Tier 3 = minimax-m3.1-flash:cloud.
- 3.3 Fail ×2 (hard gate): after a completed live run, `sessions.tier1_model/tier2_model/tier3_model` are all the literal `"unset"` (see Defects). The trace payload carries the real assignment; the session columns were never written.
- 3.4 Pass: temp-dir `tier3_model = "llama3.2:1b"` pin shown in check-ollama Tier 3; Tiers 1/2 still auto-detected.
- 3.5 all Pass: `tier3_model = "does-not-exist:latest"` → run exits 1, error/recommendation names the model with `ollama pull does-not-exist:latest`, session count unchanged (1 before, 1 after).

### Section 4 — LLMClient streaming: 6 Pass, 17 Deferred (23 boxes)

- Deferred (turn loop → 3.6, TUI display → 3.9): tokens in the TUI log panel + completion/RESULT entries (4.1 ×3, 4.2 ×3), MODEL_RESPONSE trace rows + token fields + sum invariant (4.3 ×4), `tokens_used` movement (4.4 ×2), TUI "retrying…" + resume + retry-count-in-trace (4.5 ×3), started=completed pairing with non-zero counts (4.6 ×2). Live scratch run evidence: no MODEL_RESPONSE/MODEL_CALL_STARTED rows, `tokens_used = 0` — the client is constructed but no turn is driven yet.
- Pass: run does not hang (completes exit 0); automated retry tests (`llm_retry_tests` g04 drop-then-succeed, g06 exhausted, g07 backoff — all green); all four 4.7 error tests under their real names (`llm_client_tests::g08_context_overflow_no_http`, `g14_malformed_line_is_fatal`, `g05_http_400_fatal_no_retry`, `ollama_health_tests::connection_refused_fast`).

### Section 5 — Tool calling: 8 Pass, 14 Deferred (22 boxes)

- Pass (mapped equivalents, all green): phase-scope violation (`toolcall_tests::g02`), arg validation ×3 (`g03` missing param, `g04` wrong type, `g05` invalid enum), history structure (`toolround_tests::g17`), DDE rejection ×3 boxes (`toolround_tests::g11` lists unmet criteria incl. criterion identity).
- Deferred (live ORIENT tool loop → 3.4; SQL trace variants re-verify at 3.10): 5.1 live TUI `[TOOL]`/`[RESULT]` entries and TOOL_CALL/TOOL_RESULT SQL pairing (component round-trip verified by `g01`), 5.2 zero-rows ORIENT SQL (no live calls yet), 5.4 live message-sequence boxes ×3, 5.5 live evidence-hash SQL ×2 (test `g18` covers hashes at component level), 5.6 live cache-hit SQL/timing ×3 (test `g06` covers the cache path).

### Section 6 — Structured output: 20 Pass, 1 Gap (21 boxes)

- Pass: schema derivation (`structured_tests::g01`, incl. ValidatedEditPlan required fields), invalid-enum/referential/topological validation (`g03`/`g04`/`g05`), budget/complexity category (`g10`), correction protocol (`structured_call_tests::g06` targeted one-shot, `g07` exhaustion→extraction, attempt counts), auto-corrections (`g10`/`g11` + `auto_corrections_applied`), schema-version compatibility (`g13`), old-Ollama JSON-mode fallback (`g15`, validation still runs).
- Gap ×1: no dedicated missing-required-field validation test exists (the category is inverse-covered by `g02_valid_output_passes_all_checks` only).

### Section 7 — Embedding client: 10 Pass, 4 Fail, 7 Deferred (21 boxes)

- Pass (live, after `index rebuild` + scratch run in a seeded temp repo): `entity_embeddings` count = 1 > 0, exactly one distinct model (`all-MiniLM-L6-v2`), exactly one dimensions value (384) matching the fastembed selection in the tier payload; `index status` shows the Semantic Embedding Index section with `Backend: fastembed (local ONNX)` and `Entities: 1/1 embedded (100%)`.
- 7.6 live-verified without removing anything: no Ollama embedding model is pulled on this machine, so the fastembed fallback is the native state — warning emitted ("using fastembed fallback (all-MiniLM-L6-v2, 384 dims)"), `model_name = all-MiniLM-L6-v2`, `dimensions = 384`. (Re-pull box vacuous: nothing was removed.)
- Pass ×1: embedding overhead is kept out of `tokens_used` by construction (separate `overhead_tokens` column; embedding test files green — 7/3/8 tests).
- Fail ×4: the three literal 7.3 status lines ("In-memory cache: loaded", matrix size, "Sentinels: 0") do not exist — status shows an `EntityCache:` section header with different content; and 7.7's non-zero overhead: `overhead_tokens = 0` under fastembed (local ONNX metering reports no tokens; Ollama-mode counting is test-covered only). Note the column is named `overhead_tokens`, not the checklist's `session_overhead_tokens`.
- Deferred ×7: live semantic-search quality boxes 7.4 ×3 and 7.5 ×3 (need `search_code` → 3.4; knowledge hybrid-search tests are green in the workspace suite as component evidence) and 7.6's "search still returns results" ×1.

### Section 8 — Pull-on-start recommendation: 6 Pass, 1 Fail, 3 N/A (10 boxes)

- 8.1 Pass ×4: exit 1 with no usable models (lifecycle-test evidence, `check_ollama_tests` green, plus the live invalid-override run exiting 1 with no new session), `MINIMUM (required to start):` section present, `RECOMMENDED:` tier commands present (live output shows the 1.5b/3b/7b pull lines for this 8 GB machine), no session created.
- Fail ×1: the RecommendationOnly rendering does not include the `agent run "{original_task}"` retry line (that line exists only in the `pull_failed` renderer). Live grep of the captured output: 0 occurrences.
- 8.2: applicable band (5–9 GB → Tier 3 = `qwen2.5-coder:7b`) **Pass** — this machine is 8.0 GB and the recommendation's Tier 3 command is `ollama pull qwen2.5-coder:7b`; `nomic-embed-text` appears under SEMANTIC SEARCH (test-verified T3/T14). The other three band boxes are N/A here.
- Substitution note: the "empty Ollama instance" live setup was not performed (would disturb the running server); scored from lifecycle tests + the live override/recommendation runs above.

### Section 9 — End-to-end integration: 7 Pass, 2 Fail, 15 Deferred (24 boxes)

- Deferred → Phase 3: streamed response in TUI (3.6/3.9), `[TOOL] search_code` + `[RESULT]` + answer-uses-results (3.4/3.6), TOOL_CALL/TOOL_RESULT consistency SQL and MODEL_CALL pairing SQL (re-verify 3.10), all six visual TUI elements (3.9), `total_turns`/`tokens_used` non-zero (3.6).
- Fail ×2: the session-tier SQL boxes in 9.1 and 9.4 — same `"unset"` root cause as 3.3.
- Pass: session `status` is COMPLETED (not RUNNING) after a live run; `agent session list` exit 0 listing the session with full-record JSON (lifecycle tests assert the same shape); 9.6 all Pass (workspace 401 green incl. Phase 1 knowledge tests).

### Section 10 — Error handling and edge cases: 6 Pass, 3 Deferred, 6 Gap (15 boxes)

- 10.1 Pass ×4 (LLMError paths at test level + live refusal message): ConnectionRefused→actionable error, ContextOverflow (`g08`), RetriesExhausted naming the failure (`llm_retry_tests::g06`), ModelNotLoaded path (2.3 variant + pull hint; component-tested).
- 10.2: TUI budget-color boxes Deferred (3.9); the transitions test is a **Gap** — there is no BudgetState state machine/test (BudgetTracker tests cover nominal crediting only, `g11`).
- 10.3 Gap ×4: no circuit breaker exists in the Phase 2 code as built (no breaker type, cooldown, or test — only a config reference in test helpers). This is unbuilt Phase 2 scope, not a deferral.
- 10.4: fallback selection + warning live-verified (see 7.6) = Pass ×2 (substituted: same fallback decision, made at session start rather than mid-session); the named mid-session-loss test does not exist (**Gap** ×1 — `embedding_sync_tests` covers sync, not the 3-failure switch); "subsequent search_code uses fastembed vectors" Deferred (3.4) ×1.

## Defects and follow-ups (the actionable list)

1. **[Hard] Session tier columns never populated.** `sessions.tier1_model/tier2_model/tier3_model` remain `"unset"` (defaults in `crates/agent-core/src/trace/session.rs`; run.rs records the `TierAssignment` trace event but never writes the assignment into the session row). This fails checklist boxes 3.3 ×2, 9.1 ×1, 9.4 ×1 and non-negotiable #5. Suggested fix (small, pre-Phase-3): pass the final `TierAssignment` into session creation (or UPDATE the row when the trace is recorded — note the 2.7 pull gate can change the assignment after session creation, so write at creation with the post-pull values or update at trace time) + one lifecycle assertion. Not fixed in this verification pass per plan scope.
2. **Refused-path latency 2355 ms** vs <200 ms boxes (2.2 ×2). Healthy-path check is ~0.9 s total and the network check itself is 10 ms, so the refused path cost sits in hardware probing/retry handling before the refusal surfaces. Investigate when Phase 3 touches startup ordering (3.9/3.10 diagnostics).
3. **Missing tests**: structured-output missing-required-field case (6.2); budget WARNING/CRITICAL transitions (10.2); mid-session embedding-loss switch by name (10.4).
4. **Unbuilt scope**: circuit breaker (10.3 ×4) — either build it in a Phase 2.8/Phase 3 sub-phase or amend the checklist.
5. **Checklist-text deltas** (documentation fixes if the checklist is kept): dep versions (×5), payload field names (`device`/`quality` vs `hardware_profile.primary_inference_device`/`tier_quality`), `overhead_tokens` column name, index-status literal lines (7.3), RecommendationOnly task-retry line (8.1), and the 124-vs-188 box count.

## Deferred-to-Phase-3 map (56 boxes)

- 3.4 ORIENT (`search_code` live): Section 5 live boxes (14), 7.4/7.5 semantic quality (6), 7.6 + 10.4 "search still returns results" (2), 9.1 tool boxes (3 of 6) = 25 boxes.
- 3.6 turn loop: 4.3 trace/token rows (4), 4.4 `tokens_used` (2), 4.6 pairing (2), 9.1 response-appears (1), 9.4 turns/tokens (2) = 11 boxes.
- 3.9 TUI live data: 4.1 TUI tokens (1), 4.2 streaming visibility (3), 4.5 TUI retry warning (1), 9.1 tokens-stream (1), 9.3 visual elements (6), 10.2 TUI budget colors (2) = 14 boxes.
- 3.10 first full run: 4.1 completion/spinner (1), 4.5 resume + retry-count-in-trace (2), 9.1 answer-uses-tool-results (1), 9.2 consistency SQL (2) = 6 boxes.

## Verdict

Phase 2's components are verified: build gates clean, 401 tests green, live health check / tier assignment / overrides / recommendation / embedding population all exercised against the real Ollama. The literal "124/124" bar cannot be met before Phase 3 by design (56 deferred boxes need the turn loop), and the checklist's own box count is understated (188 written). Against applicable boxes: **104 Pass / 18 Fail / 7 Gap**. Of the 18 Fails: 11 are checklist-text deltas (5 dep versions, 2 payload-schema literals, 3 index-status literals, 1 RecommendationOnly task line), 2 are refused-path timing, 4 boxes come from the single session-tiers defect, and 1 is the fastembed overhead meter reading zero. Recommendation: fix defect #1 (session tiers) before Phase 3 begins — it is the only hard-gate failure rooted in Phase 2 code — then proceed to Phase 3 with the deferred map above as the 3.10 checklist.
