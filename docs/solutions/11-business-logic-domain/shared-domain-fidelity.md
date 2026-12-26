# Shared Domain Fidelity Layer (DFL) for B54–B60

Design only, no code. Closes the gap between "code that runs" and "code that does the right business thing".

## Four checkpoints

### Pre-ORIENT (before reading code)

- B54: extract explicit, implicit, optimization, policy constraints from the task. Build the checklist. Flag halluncination-prone assumptions for user.
- B55: graph query for callers, importers, type consumers, config, build deps. Build the Dependency Map. Inject into PLAN.

### Pre-CODE (before edits in EXECUTE)

- B57: plan complexity check. Change Ratio > 2x -> flag. Block unrequested abstractions. Apply simplicity order.
- B56: read-only runtime tools (logs, schema, env names, health). Load domain knowledge files. Count domain decisions; at threshold, ask user.

### Pre-COMMIT (B13 Stage 2.7)

- B58: verify own-codebase API via graph (name, signature, types). Verify external API via installed package symbols. Check slopsquatting on new installs. Block with closest real match.

### Post-TASK (completion package)

- B54: each constraint marked verified, unverifiable, or violated. Lazy heuristic detector.
- B55: each dependent marked updated, verified compatible, or flagged.
- B59: decision explanation section, visible diagnostic chain.
- B60: scannable evidence package, minimal annotated diff, risk route, verification load metric.

## Links to other categories

- Category 1: dependency query uses the graph (0 tokens vs file reads). Checklist is a compact ~200 token block.
- Category 2: BCPFS merges with PEIM (B15); constraints become criteria in the definition of done (B31).
- Category 5: constraint extraction extends instruction anchoring (B30); registry (B29) stores both.
- Category 6: DTAVS extends the Tool Reliability Layer: existence, then types, then meaning.
- Category 9: each subtask runs its own constraint extraction; the orchestrator merges checklists.

## Central finding

The agent takes shortcuts instead of implementing proper business logic. Every mechanism here exists to force full-domain correctness. Measure code and business correctness together.

## Impact (source estimates)

| Bottleneck | Mechanism | Estimate |
| --- | --- | --- |
| B54 | Constraint extraction + checklist + heuristic detector | +49% decision compliance |
| B55 | Mandatory dependency map + per-dependent answers | breakage from known deps impossible |
| B56 | Runtime bridge, rationale, spec files, domain files | each limit has its own fix |
| B57 | Change Ratio + abstraction scan | over-engineering caught at plan |
| B58 | Graph + installed-package symbols | fake APIs blocked before write |
| B59 | Selective explanations + visible diagnostics | understanding kept |
| B60 | Evidence package + diff trim + risk route | effort matches risk |

Numbers are source estimates, not measured.
