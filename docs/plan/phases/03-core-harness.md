# Phase 3 — Core Harness (Minimum Viable Agent)

Goal: the agent completes a simple task end to end. All four phases run. Tools dispatch. This is the MVP milestone: a working agent, even if many quality layers are not active yet.

| Sub-phase | What gets built |
| --- | --- |
| 3.1 | PHA phase state machine: `ORIENT → PLAN → EXECUTE → VERIFY` moves, phase-scoped tool schemas, turn counters per phase — **Done** ([record](../subphases/03-core-harness/3.1-pha-state-machine.md); middle scope: stub tool registry, real tools land 3.6/3.7) |
| 3.2 | Prompt injection: all four phase system prompts as `const` strings. PinnedBuffer always sits in Layer 1 — **Done** ([record](../subphases/03-core-harness/3.2-prompt-injection.md)) |
| 3.3 | Tool dispatch registry: TRL Stage 0 only (tool name lookup and phase scope check). All 16 tools reachable. — **Done** ([record](../subphases/03-core-harness/3.3-tool-dispatch-registry.md)) |
| 3.4 | ORIENT phase: `search_code`, `get_entity`, `get_file`, `get_callers`, `get_dependencies` active. Parse the TaskPlan output. — **Done** ([record](../subphases/03-core-harness/3.4-orient-phase.md)) |
| 3.5 | PLAN phase: PLAN-A/B/C in order. Build the TDG (Task Dependency Graph) from model output. — **Done** ([record](../subphases/03-core-harness/3.5-plan-phase.md)) |
| 3.6 | EXECUTE phase: `edit_file`, `create_file`, `run_command`, `run_tests`, `git_*` active. Turn loop runs. — **Done** ([record](../subphases/03-core-harness/3.6-execute-phase.md)) |
| 3.7 | VERIFY phase: `task_complete` active. Basic DDE check (all four criteria). Session marked COMPLETED. — **Done** ([record](../subphases/03-core-harness/3.7-verify-phase.md)) |
| 3.8 | Session save: `agent session resume <id>` restores an interrupted session from SQLite — **Done** ([record](../subphases/03-core-harness/3.8-session-resume.md)) |
| 3.9 | TUI live data: phase bar, turn counter, budget bar show real session state — **Done** ([record](../subphases/03-core-harness/3.9-tui-live-data.md)) |
| 3.10 | First full run: `agent run "add a function X to file Y"` completes end to end on a real repo — **Done** ([record](../subphases/03-core-harness/3.10-first-full-run.md)) |

**Phase 3 core harness complete** (PHA loop, checkpointing, interruption handling, consistency-verified resume, live TUI, and the first full run validated end-to-end on a local model).

Phase 3 complete checklist sign-off (live-verified 2026-12-31; 215 pass / 19 fail-or-deferred / 19 visual-pending of 253 enumerated boxes, deviation register D1–D15): [record](../subphases/03-core-harness/phase3-complete-checklist.md)

## Phase 3 gate (MVP milestone)

The agent takes a simple task, makes a plan, makes edits, runs tests, and declares completion. Quality layers are small, but the core loop works. This is the first runnable agent.

## Related files

- `../README.md` — plan overview.
- `../../spec/prompts.md` — phase prompts.
- `../../spec/tools.md` — 16 tool schemas.
- `../../spec/tdg.md` — TDG structs.
