# B55 · Cross-File Dependency Blindness — Solution

Severity: HIGH. Category: 11 Business logic and domain. Form: design only, no code.

## Problem

- The agent edits the file the user named. Local tests pass. Other files depended on it and now break.
- Typical path: the agent reads a few matching files and misses a config or cross-file dependency.
- A structural graph finds callers, imports, and type users. A similarity search does not.
- Docs can be wrong. If AGENTS.md names folders that no longer exist, or states a rule the code already breaks, the agent gets mixed signals: the text says one thing, the code shows another.

## Solution: Pre-Edit Dependency Mandate (PEDM)

### Principle: no edit without a dependency map

Extends the impact map (B15, PEIM). The map becomes mandatory input to planning, not an optional output.

### Dependency query (before PLAN, automatic)

For every entity in scope, run graph queries:
- Callers: who calls it? Depth 2.
- Importers: which files import the entity or its file?
- Type dependents: for a type or interface, who implements it or depends on its shape?
- Config dependents: which code reads this config value?
- Build dependents: what generates this file and what uses it?
- Cross-language consumers: frontend callers of an API endpoint; clients of a schema.

Result: a structured Dependency Map of all entities that a change could affect.

### Mandatory acknowledgment in PLAN

The plan must answer for each dependent:

| Question | Result |
| --- | --- |
| Will it break? (yes / no / unknown) | Based on planned change type |
| Needs update? | Yes -> mandatory edit in the plan |
| Verify without change? | Yes -> add to the MUST VERIFY list (B31) |
| Out of scope? | Yes -> flag as a known side effect in the report |

This stops the classic failure: `validate_token()` edited, its tests pass, nobody sees that `auth_middleware` and `api_handler` call it and assume the old return type.

### Config and build dependency detection (not in the call graph)

- DB migration file must match the app schema.
- Generated file regenerated from a source; editing it is pointless or harmful.
- Env var documented in one place, read in many.
- Build flag that changes compiled behavior.

Checks: content patterns and generation headers for generated files; model entity changed -> check migrations; find all readers of the same env var.

### Surprising connection surfacing

Include low-probability cross-module edges the developer would not expect. Mark them "non-obvious dependency" with the relation type. The agent or user can accept them, but they are not silently dropped.

## Impact (source estimates)

A graph lookup for a signature is much cheaper than reading a 500-line file. Cross-file breakage from known dependencies becomes structurally impossible: the plan must address each one.
