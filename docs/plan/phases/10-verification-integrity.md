# Phase 10 — Verification Integrity System (VIS) and VFEP

Goal: tests cannot be gamed. Flaky tests are classed right. User pressure cannot skip checks. The agent stops only when tests really pass.

| Sub-phase | What gets built |
| --- | --- |
| 10.1 | BARD (flaky test baseline): record a baseline before the task, class failures (NEW, PRE_EXISTING, NEWLY_FLAKY, KNOWN_FLAKY), keep a flaky list |
| 10.2 | BARD rerun rule: 2 extra runs for NEWLY_FLAKY. Move to NEW_FAILURE if it fails every time. |
| 10.3 | TETIS (test integrity guard): pre-task test quality snapshot (assertion count, strength, mock scope, AST fingerprint) |
| 10.4 | TETIS diff analysis: NQD (net quality delta) and WEAKENING detection. BLOCKER at -3 NQD. |
| 10.5 | TETIS mutation check: targeted mutation on new tests, fail when a mutation is not caught |
| 10.6 | EOSB (sycophancy block): S1/S2/S3 trigger classes, forced re-check, pressure count |
| 10.7 | VFEP L1: syntax and lint. Pre-flight link (already SIM Layer 5, now formal L1). |
| 10.8 | VFEP L2: existing tests. BARD-classed test run after each edit. |
| 10.9 | VFEP L2.5: business checks. Constraint satisfaction, data-layer defect detection. |
| 10.10 | VFEP L3: typecheck. Incremental check on changed files only. |
| 10.11 | VFEP L4: test generation. New tests for uncovered entities, checked with mutation sanity. |
| 10.12 | VFEP L5: full suite once at task end. Feeds CompletionEvidence. |
| 10.13 | ERCP (evidence-required completion): build the CompletionEvidence struct. Every field is needed for the DDE gate. |

## Phase 10 gate

- The agent cannot weaken a test assertion and pass the completion gate.
- PRE_EXISTING failures are ignored by default.
- If the user says "it's fixed", the agent re-runs the check; it does not accept it.
- CompletionEvidence is fully filled before `task_complete` is accepted.

## Related files

- `../README.md` — plan overview.
- `../../spec/completion-evidence.md` — evidence struct.
- `../../architecture/breakdown/layers/11-verification-integrity.md` — VIS design.
