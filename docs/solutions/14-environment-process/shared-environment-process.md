# Shared Environment & Process Control Architecture (EPCA) for B68–B72

Design only, no code. Sits between the agent's reasoning and the operating environment. Every technical claim and number is a source estimate.

## Principle

The agent reasons about code, but the problem is often not in the code. The EPCA handles the boundary between the agent's model of the repo and the real state of the environment. Correct code cannot fix an unavailable service, an interactive prompt, an impossible task, a messy history, or a missing index.

## Stage order

### Session start

1. **B70 feasibility gate (FPIDS)**: five read-only checks: permission, dependency (resolver dry-run), circular imports, resources, API capability. Any INFEASIBLE -> Impossibility Declaration -> STOP before PLAN. FEASIBLE_WITH_MANIFEST_CHANGE -> first step in PLAN.
2. **B71 working state snapshot (GDES)**: record user hunks in the protected work registry. Read branch, protection status, and HEAD state. Load git conventions from the repo.
3. **B72 schema graph (SAMI)**: parse migrations, build the schema graph, probe the live schema, report differences.

### On every process call (B69)

4. Classify the call: ATOMIC, BUILD, INTERACTIVE, or BACKGROUND.
5. INTERACTIVE: apply the non-interactive transformation. Unknown and no flag -> BLOCK with alternatives.
6. BUILD: tiered timeout. 10s atomic threshold, 5-minute base, +60s per progress signal, 30-minute hard cap. Report BUILD_TIMEOUT or BUILD_KILLED_STALLED as such.
7. BACKGROUND: check ports, run a 30s startup health check, register in SQLite, monitor between turns, inject an unexpected-exit notice into the next turn.

### On every process failure (B68)

8. Classify the layer: exit code, innermost frame, message patterns in order E > D > N > C, then up to 2 turns of read-only probes. Low confidence -> default E.
9. Only layer C allows an edit. E and N are reported with a resolution step. D is fixed via the manifest or becomes an impossibility.

### During execution (B70)

10. Count same-root-cause failures across different approaches by ESCE layer and pattern. Threshold: 3 at NOMINAL budget, 2 at WARNING, 1 at CRITICAL. On trigger, run the impossibility review. Confirm -> declaration, stop model calls, keep the budget.

### On every git action (B71)

11. Pre-stage: drop protected user hunks from staging.
12. Pre-commit: check single topic by graph community (propose split if many), build the type/scope/description message from data, block protected branches and detached HEAD, run the B13/B48 pre-flight gate.
13. PR: structured template filled from the action trace and verification evidence.

### On every migration (B72)

14. Order validation: monotonic versions, FK targets exist, complete rollback.
15. Five safety checks: data preservation, FK impact, FK index, NOT NULL backfill, DDL atomicity. All must pass.
16. Impact: add ORM models to MUST EDIT, list raw SQL candidates, add an N+1 advisory for new FKs.

## Shared data (`.agent/agent.db`)

`schema_graph`, `migration_graph`, `process_registry`, `error_classifications`, `feasibility_checks`, `protected_work_registry`.

## Links

- **Category 2 (B09 SIM)**: ESCE subdivides SIM Layer 2 execution failures into C/D/E/N; only C authorizes editing.
- **Category 7 (B37 SEL)**: GDES extends git safety from destructive actions to quality. Both read the protected work registry.
- **Category 10 (B53 CGL)**: FPIDS shares budget state. The threshold drops as the budget falls.
- **Category 11 (B55 DFPEP)**: SAMI adds schema nodes to dependency traversal before edits that touch models or queries.
- **Category 12 (B63 EIL)**: ORM-generated migration files are SEMI-DERIVED: edit is allowed, with the normal freshness and shadow-buffer checks.
- **Category 13 (B66 BARD)**: test results from a killed build (BUILD_KILLED_STALLED) are not classified as regressions. Re-run them in a fresh ATOMIC call.

## Impact (source estimates)

| Bottleneck | Solution | Mechanism | Estimate |
| --- | --- | --- | --- |
| B68 | ESCE | 4-layer taxonomy, frame origin, priority patterns, probes, pre-edit gate | No code edits for E/D/N failures |
| B69 | PECL | Interaction models, transformation table, tiered timeout, process registry | No prompt hangs; no false build failures; process state known |
| B70 | FPIDS | 5-check gate, runtime accumulation, budget-adjusted threshold, declaration | Infeasible-task waste bounded at the gate or at first detection |
| B71 | GDES | Graph scope check, data-filled messages, protected hunks, branch checks | No mixed commits, user work safe, standard PR text |
| B72 | SAMI | Schema graph, 5-check gate, order checks, FK traversal, ORM impact | Bad migrations blocked before apply |

Numbers are source estimates, not measured.
