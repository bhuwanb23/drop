# B56 · Four Deeper Structural Limitations — Solution

Severity: CRITICAL. Category: 11 Business logic and domain. Form: design only, no code.

## Problem

Four limits cut across all task types:

1. **No runtime context.** The agent reads code but cannot see live DB state, current third-party API behavior, prod config, or load-only errors.
2. **Long-horizon coherence loss.** On long tasks it loses why it is making each decision. Early reasoning does not reach late edits; the link from goal to edit weakens.
3. **No judgment for implicit constraints.** It does not know team knowledge: this ORM version has a bug, compliance bans this log pattern, the team never uses feature X.
4. **No domain expertise.** Financial rounding, health data rules, logistics optimization need knowledge a general coding agent lacks. Failures here are not about raw coding skill.

## Solution: Four-Point Structural Augmentation (FPSA)

One answer per limit.

### 1. Runtime context bridge

Safe, read-only, pre-approved tools in ORIENT:
- Log tail, parsed and filtered by entity names from the graph.
- Real DB schema (actual DB, not the ORM model).
- Env var list: names and types, never values (B37).
- Service health: up/down, latency, error rate.

Runtime-to-code linking: an error naming `UserLoader.batch_load` is resolved by the harness to its code location, edit history, and callers. The agent does not trace by hand.

Limits: read-only, rate-limited, project-scoped. No network calls, no external services, no privilege gain.

### 2. Long-horizon coherence anchoring

Extends B09.
- Decision rationale preservation: significant business decisions ("filtering vendors by address because of regional sourcing policy") go to the scratchpad (B43) with a tag. At each plan step, the monitor (SIM) checks the edit against recorded rationales.
- Business milestone checkpoints: beside technical ones (lint, tests), track "constraint X met", "optimization applied", "policy Y checked". These survive compaction with the technical state.

### 3. Implicit constraint capture

Three sources:
- Project Memory (B45): add category `DomainConvention` for business rules stated in earlier sessions. Also the constraint registry (B29).
- Spec files (AGENTS.md and similar): read and indexed at session start. Higher trust than code comments. Their rules enter the constraint registry.
- Ask on ambiguity: when domain knowledge would change the code (price rounding, auth flow, retention) and it is absent from code, memory, and spec files, ask a targeted question (B32 style): "This needs [rule]. Do you have a policy?"

### 4. Domain knowledge augmentation

- Domain files `.agent/domain/[domain].md`: human-written rules (rounding, PHI handling, tax). Loaded at session start as high-priority context.
- Domain constraint templates: for multi-tenant SaaS, e-commerce, fintech, health. Applied when the domain is detected from the code. Multi-tenant -> tenant isolation checks; finance -> currency and rounding checks.
- Error accumulation awareness: track domain-sensitive decisions in the task. Above a threshold (default 5, configurable), show all domain decisions to the user before continuing. A confirm point, not a stop.

## Impact (source estimates)

Each limit gets its own mechanism instead of one weak general fix.
