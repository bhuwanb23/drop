# Phase 11 — Environment and Process Control (EPCA)

Goal: the agent classes every error source correctly. Interactive prompts never hang. Impossible tasks are found early. Git history stays clean. Database migrations are safe.

| Sub-phase | What gets built |
| --- | --- |
| 11.1 | ESCE (error source classification): exit code → stack trace origin → pattern match → probe run → class E/D/N/C |
| 11.2 | ESCE in SIM: E/D/N classes stop the loop check and ask the user. Class C allows code edits. |
| 11.3 | PECL (process control): classes ATOMIC, BUILD, INTERACTIVE, BACKGROUND. Table of non-interactive flags. |
| 11.4 | PECL timeouts: 10 s, 5 min base, +60 s per progress signal, 30 min hard max. Split BUILD_TIMEOUT and BUILD_KILLED. |
| 11.5 | PECL background registry: kept in SQLite, port conflict check, light health checks between turns |
| 11.6 | FPIDS pre-task gate: 5 checks (permission, dependency, circular, resource, API), run async during ORIENT |
| 11.7 | FPIDS runtime count: count failures with the same root cause, declare impossibility with structured evidence |
| 11.8 | GDES (git discipline), Rules 1–5: small scope, commit message, branch safety, protected work, PR quality |
| 11.9 | GDES protected work list: snapshot of user uncommitted changes at session start, selective staging check |
| 11.10 | SAMI (schema-aware migration intelligence): schema graph from migration files, migration order check |
| 11.11 | SAMI 5-check gate: data kept, FK impact (BFS), index coverage, NOT NULL multi-step, DDL atomicity |
| 11.12 | SAMI ORM impact: schema changes spread to the code graph as MUST EDIT entities |

## Phase 11 gate

- `npm install` auto-adds `--yes`.
- A missing env var is class E; no code edit is tried.
- An impossible task (circular dependency) is declared impossible within 3 turns.
- Multi-topic staged changes get a split proposal.
- A NOT NULL migration on an existing table gives a 3-step plan.

## Related files

- `../README.md` — plan overview.
- `../../architecture/breakdown/layers/12-environment-process.md` — environment layer.
- `../../solutions/14-environment-process/` — B68–B72.
