# B70 · Task Impossibility Recognition Failure — Solution

Severity: HIGH. Category: 14 Environment and process. Form: design only, no code.

## Problem

- B27 found that early stopping usually hurts real tasks. B70 is the boundary: when more attempts cannot succeed, more attempts only burn budget.
- Not B12. B12 catches a loop of the same action. Here the agent tries different approaches that all hit the same structural wall.
- Five classes: permission (no write access), dependency (no version satisfies both), circular dependency (language cannot resolve the cycle), resource (disk, RAM, GPU), API or capability (feature missing or license blocked).

## Solution: Feasibility Pre-Check and Impossibility Declaration System (FPIDS)

### Principle: structural infeasibility is cheaper to detect than to exhaust

- Run at two points: a read-only gate before planning, and a runtime accumulation monitor.

### Pre-task gate (ORIENT phase, read-only)

1. **Permission**: find write targets from task verbs (modify, create, delete, install, configure). Probe write access on each, or check the privilege tier. Result: FEASIBLE or INFEASIBLE_PERMISSION with the path and permission bits.
2. **Dependency**: if the task adds or changes packages, run the resolver in dry-run mode (pip, npm, cargo, go, bundle). On failure, classify the conflict: fixable by a manifest bound (FEASIBLE_WITH_MANIFEST_CHANGE) or not (INFEASIBLE_DEPENDENCY with the conflict graph).
3. **Circular dependency**: use the knowledge graph import edges and language tools (madge, cargo check, go build, Python AST check) on the task subgraph. Result: INFEASIBLE_CIRCULAR with the cycle path.
4. **Resource**: if the task needs known resources (model training, big build, large migration), compare needs with disk, RAM, and GPU free. Result: INFEASIBLE_RESOURCE with need and available amount.
5. **API capability**: if the task needs an external API feature, send one minimal authenticated request. A 404, 403, or missing feature -> INFEASIBLE_API with endpoint and response.

Any INFEASIBLE result produces an Impossibility Declaration at once and stops before PLAN. FEASIBLE_WITH_MANIFEST_CHANGE becomes the first step in PLAN.

### Runtime accumulation monitor

- Trigger: 3 failures with the same root cause (same ESCE layer and same error pattern) across different approaches (not the same repeated command).
- On trigger: pause exploration and ask one structured question: is a structural condition blocking every approach? If confirmed, issue the declaration.
- The agent at the same job still gets a different code path counted, so diverse searching is not cut short.
- Budget-adjusted threshold: NOMINAL 3, WARNING (60–80% used) 2, CRITICAL (80–95% used) 1.

### The Impossibility Declaration

A structured terminal record with:

- Category: PERMISSION, DEPENDENCY, CIRCULAR, RESOURCE, or API.
- Confidence: HIGH or MEDIUM.
- Specific constraint, with the exact conflicting condition.
- Evidence: at least three observations, including one from a different approach.
- What was attempted.
- What would make it feasible, as a concrete action.
- Adjacent work that is not blocked.

After the declaration: zero more model calls on this task. The budget is preserved. The developer gets the declaration as the task result. The action trace records it with the evidence.

### Integration with budget control (B53)

- Pre-task INFEASIBLE stops before any ORIENT turns.
- Runtime declaration stops the budget at once.
- The declaration itself costs about one model call (source estimate).

## Impact (source estimates)

Infeasible tasks stop at the gate or after a small number of observations instead of at budget exhaustion. Estimates come from the source, not from measurements.
