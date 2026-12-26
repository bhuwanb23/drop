# Flow 4 — Shared Data and Feedback Loops

All state lives in one SQLite file: `.agent/agent.db`. Layers communicate through tables and typed signals, not free text.

## Main data flows

```mermaid
flowchart LR
  SIM["Session Monitor"] -.->|needs entity context| K["Knowledge Layer"]
  K -.->|"entity + dependency data"| SIM
  SIM -.->|"context pressure signal"| CSL["Context Sovereignty"]
  EIL["Edit Integrity"] -->|evidence| V["VFEP / Verification"]
  V -->|evidence package| DDE["DDE completion gate"]
  DDE -.->|"gap list"| SIM
  EPCA["EPCA"] -.->|"impossibility + budget stop"| CGL["Cost Governance"]
  DPEL["DPEL sensors"] -->|"a11y, race, audit"| V
  SCSG["SCSG"] -.->|"pre-install gate"| PECL["PECL process layer"]
  K -.->|"graph feeds all layers"| ALL["All layers"]
```

## Core tables (shared foundation)

| Group | Tables |
| --- | --- |
| Code knowledge | `code_entities`, `import_graph`, `call_graph`, `constraint_registry`, `git_conventions` |
| Tests | `test_baselines`, `flaky_registry` |
| Database | `schema_graph`, `migration_graph` |
| Runtime | `process_registry`, `action_trace`, `error_attributions`, `user_overrides` |
| Memory and supply chain | `session_memory`, `package_audit_cache` |
| Domain sensing | `visual_regression_baselines`, `concurrency_graph`, `license_compatibility_matrix`, `vulnerability_db_cache`, `popular_package_names` |
| Coordination | `handoff_records`, `trace_spans`, `semantic_conflicts`, `integration_tests`, `verification_evidence`, `coordination_metrics` |

## Feedback loops

1. **Completion loop:** VFEP evidence -> DDE gate -> gap list -> SIM -> next EXECUTE turn.
2. **Planning loop:** SIM detects drift -> re-inject ValidatedEditPlan -> model corrects course.
3. **Knowledge loop:** EIL Stage 5 updates read cache and graph -> later lookups use fresh data.
4. **Budget loop:** FPIDS infeasibility or LBEA state -> stop or lower limits -> no more model calls.
5. **Package loop:** SCSG audit cached in project memory -> next session reuses it for the same version.
6. **Test loop:** BARD baseline + flaky registry -> classify failures -> ignore old, fix new.
7. **Constraint loop:** HCR counts violations -> escalate rule state -> next turn has stricter constraints.

## Coordinates and rules

- One writer path per table. Layers read shared tables; they do not keep private copies.
- FTS5 BM25 indexes are on all searchable tables.
- Single binary, single file. No external services are required (source design).

## Related docs

- `../../../solutions/15-domain-specific-blind-spots/shared-domain-perception.md`
- `../../../solutions/09-multi-agent-coordination/shared-coordination-architecture.md`
- `../../solution-layers.md`
