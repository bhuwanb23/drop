# Category 14: Environment and Process

Telling "my code is wrong" from "the world is wrong."

## B68 · Environment vs Application Error Confusion — HIGH

- Agent cannot tell "my code has a bug" from "runtime, dependencies, config, or network is broken."
- Changes working app code when the real cause is a missing env var, wrong Python version, unavailable service, or network block.
- Fix: classify the error source first (code, env, dependency, network) before editing.

## B69 · Interactive Process Handling Failure — MEDIUM

- Agent cannot handle CLI prompts that need input (y/n, passwords, interactive installers).
- Also fails on long builds past tool timeouts and background processes that need monitoring.
- Fix: add non-interactive flags, timeouts, and background process tracking to the tool layer.

## B70 · Task Impossibility Recognition Failure — HIGH

- Agent keeps trying work that cannot succeed: missing permissions, incompatible library versions, circular dependencies, hardware limits.
- Distinct from B12: it may try many different paths, but the task itself is infeasible.
- Fix: feasibility pre-check. Stop and report impossibility with evidence.

## B71 · Git Operation Quality Degradation — MEDIUM

- Beyond destructive actions (B37): sloppy commit messages, mixed unrelated changes in one commit, wrong branch, weak PR text, overwriting uncommitted user work.
- Reduces reviewability and trust.
- Fix: add git rules to the constraint registry. One topic per commit. Never touch user changes.

## B72 · Database/Migration Blindness — MEDIUM-HIGH

- Agent misses schema relations, migration order, constraint effects, and data integrity rules.
- Bad migrations: cannot run safely, break foreign keys, lose data, add N+1 queries.
- Fix: add schema and migration nodes to the repo graph. Check migration order and constraints before apply.
