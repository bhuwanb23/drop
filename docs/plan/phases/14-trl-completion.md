# Phase 14 — TRL Completion (Full 7-Stage Pipeline)

Goal: every tool call passes all 7 TRL stages. No tool call skips checks.

| Sub-phase | What gets built |
| --- | --- |
| 14.1 | TRL Stage 1, schema check: required params, types, enum values, range checks |
| 14.2 | TRL Stage 2, semantic check: file exists, entity exists, command safe per SCCAG |
| 14.3 | TRL Stage 3, suppression check: is the data already in context? Can the graph answer? Return cached result. |
| 14.4 | TRL Stage 4, dedup check: same call in this session? Return cached result with a freshness window. |
| 14.5 | TRL Stage 5, permission check: phase scope, tier authorization, user approval gate |
| 14.6 | TRL Stage 6, sandbox run: `tokio::process`, env filter, path containment |
| 14.7 | TRL Stage 7, result injection and ack tracking: detect Tool-Skip, Result-Ignore, Output-Fabrication |

## Phase 14 gate

- A tool call with the wrong param type fails at Stage 1 with a clear error.
- A duplicate `get_file` call returns the cached result.
- A tool call outside phase scope is blocked at Stage 0.
- A tool result the model ignores is detected and shown.

## Related files

- `../README.md` — plan overview.
- `../../spec/tools.md` — 16 tool schemas.
- `../../architecture/breakdown/layers/05-tool-reliability.md` — tool reliability layer.
