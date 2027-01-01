# Phase 4 — Session Intelligence Monitor (SIM)

Goal: the agent has per-turn intelligence. All 7 SIM checks run every turn. The agent stops looping, stays on plan, and ends at the right time.

| Sub-phase | What gets built |
| --- | --- |
| 4.1 | SIM runner: runs all 7 checks in order in under 100 ms before the model gets the next turn (source estimate) — **Done** ([record](../subphases/04-session-monitor/4.1-sim-runner.md); chassis only: 7 Pass stubs, real checks land 4.2–4.9) |
| 4.2 | PEVG calculation: progress score from the action trace, state detection by threshold — **Done** ([record](../subphases/04-session-monitor/4.2-pevg-flae.md); weighted guide engine + FLAE attribution LAYER_1–4 with LAYER_1 turn-blocking, sidecar plumbing into verdict/TUI/`ExecutePhaseState`; live: 30 SIM rows all Proceed with `pevg_score`∈[0,1], checkpoint streak/score/state/attribution verified — terminal COMPLETED not reached in 2 attempts due to pre-existing node-detector/model variance, FLAE never intervened) |
| 4.3 | SIM Layer 1, checkpoint check (TECCS): detect a frozen solution, save edit-commit checkpoints — **Done** ([record](../subphases/04-session-monitor/4.3-teccs-checkpoint.md); pure TECCS evaluator (PEVG-spike / first-all-pass / interval / pre-risky + frozen detector, cooldown with T2 override) with loop-mediated git checkpoints (`chore(agent-checkpoint)` commits staging only session-edited files) + extended CHECKPOINT trace (trigger/pevg/frozen); live: 3 checkpoint commits incl. a PEVG-spike save, 8 detailed CHECKPOINT rows, hashes persisted in state — terminal halt variance unchanged from 4.2) |
| 4.4 | SIM Layer 2, attribution check (FLAE): L1/L2/L3/L4 failure class, model retry rule — **Done** ([record](../subphases/04-session-monitor/4.4-flae-retry.md); FLAE formalized with the retry rule — pure `RetryPolicy` eligibility (tier/budgets/budget-state), loop-mediated counts + same-turn tier escalation (EXECUTE normally Tier 2 → escalate 2→3, EGCE preview), `TraceEvent::ModelTierEscalation` + DB v27, guide-format LAYER_1 developer message, same-run attribution rebind for Layers 3–7; live: 2 escalation rows (2→3, counts persisted), 11 checkpoints (4.3 intact) — terminal halt variance unchanged from 4.2/4.3) |
| 4.5 | SIM Layer 3, plan anchor check: detect plan drift, put the ValidatedEditPlan back in context — **Done** ([record](../subphases/04-session-monitor/4.5-plan-anchor.md); five-class drift detector consuming Layer 2's same-run LAYER_3 attribution, severity modulation + false-positive suppression, Sections 1–4 anchor builder (<400 tok) via `InjectedPlanAnchor(String)`, loop-mediated drift counter (3+ → round-boundary history trim + `TraceEvent::ContextTrimmed`/DB v28, 5+ HIGH → Block reset), `[phases] anchor_*` config; live: 7 Layer-3 Warn rows, counter increment/reset observed, 16 checkpoints + 3 escalations intact; post-fix run DB-verified 3× CONTEXT_TRIMMED (9/10/9 msgs) before an environment shell failure killed the resume) |
| 4.6 | SIM Layer 4, loop check (MLLD): exact repeat, semantic similarity, oscillation. Edit-Test cycles are allowed. — **Done** ([record](../subphases/04-session-monitor/4.6-mlld-loop.md); pure detector over a new 10-turn evidence-hash window (Edit-Test protection, exact repeats with LAYER_4 run_command leniency, semantic entity/search grouping with loop-side fastembed query embeddings + lexical fallback, P1/P2/P3 oscillations), PEVG + consecutive-streak adjustment ladder, LOW kept invisible-Pass via a `loop_signal` sidecar while the loop persists the counter (reset on clean Pass), Pattern-2 arms a one-shot TECCS `LAYER4_REQUESTED` checkpoint consumed next turn, `[phases] loop_detection_window_turns=10`, schema stays v28; live (llama3.2:1b): Layer 4 ran every EXECUTE turn with zero firings, loop blobs written (0/false), checkpoints/escalations intact — 1B budget halt unchanged) |
| 4.7 | SIM Layer 5, pre-flight check: syntax, lint, and type gate before any edit is applied. Blocks broken writes. — **Done** ([record](../subphases/04-session-monitor/4.7-preflight.md); prospective gate inside `edit_file`/`create_file` (shared shadow via the 3-stage fuzzy matcher; Tree-sitter syntax scoped to changed lines + already-broken-file guard, Rust return-type/struct heuristics, `rustfmt --check` lint with templates + cache + 2s timeout) blocking broken writes with rich soft-errors before disk, plus retrospective `PreFlightCheck` at `checks[4]` fed by a shared recorder the loop drains into persisted `(path, kind)` failure counters (blob + resume, schema stays v28); `[phases] preflight_enabled`/`preflight_lint_timeout_ms`; live (llama3.2:1b): gate never invoked (model's only edit failed schema validation), VERIFY model call stalled on ollama and was killed, one resume halted on exhausted VERIFY turns — no PreFlight rows, blob `[]`, disk untouched; prospective behavior proven by T12/T13/T20 tests) |
| 4.8 | SIM Layer 6, completion check (GVP): graded verification, confidence-based stop, stop lag prevention |
| 4.9 | SIM Layer 7, coverage and location check (PEIM + MSRP): open MUST EDIT items block completion. Detect navigation traps. |

## Phase 4 gate

- The agent does not loop on the same action.
- The agent re-reads the plan after drift.
- The agent stops at the right completion point.
- Pre-flight blocks broken edits before they reach disk.
- The loop detector lets an Edit to Test to Edit cycle run.

## Related files

- `../README.md` — plan overview.
- `../../spec/pevg.md` — progress score.
- `../../architecture/breakdown/layers/02-session-monitor.md` — SIM design.
