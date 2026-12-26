# Attack Plan

Three phases; systems mapped to bottlenecks. Updated with wave 3 (B61–B75).

## Phase 1: Foundation

| System | Bottlenecks solved | Why first |
| --- | --- | --- |
| Constraint Registry | B28, B29, B30, B37, B71 | 40.4% of safety incidents. Also git rules (B71). |
| Observability Layer | B31, B38, B53 | You cannot fix what you cannot see. |
| Structured Compaction | B41, B42, B43, B44 | 84% of tasks fail past 15 loops. |
| Schema-Validated Tools | B33, B34, B35, B36, B61, B69 | Tool errors, edit apply check (B61), process control (B69). |
| Model Router (3-tier) | B50, B51, B52 | $100 → $15 per run. |

## Phase 2: Intelligence

| System | Bottlenecks solved | Why second |
| --- | --- | --- |
| Repo Knowledge Graph | B01, B02, B03, B11, B55, B63, B72 | Reads are 76% of tokens. Mark derived files (B63); add schema nodes (B72). |
| Completion Verifier | B04, B14, B31, B48, B64, B65, B66 | Stop early; block placeholders (B64); check test integrity (B65); baseline flaky tests (B66). |
| Ambiguity Detector | B10, B16, B32, B54, B67, B68 | Ask before guessing; re-verify on user "fixed" (B67); classify error source (B68). |
| Scope Enforcer | B18, B19, B28, B57, B62, B70 | Stop extra changes; match style (B62); feasibility pre-check (B70). |

## Phase 3: Persistence and scale

| System | Bottlenecks solved | Why third |
| --- | --- | --- |
| Project Memory | B20, B45, B08 | Cross-session learning. |
| Conditional Multi-Agent | B46, B47, B49 | Only when one agent cannot handle it. |
| Security Scanner | B39, B40, B23, B74, B75 | Deterministic checks; concurrency analysis (B74); dependency audit (B75). |
| Developer Experience | B21, B59, B60, B73 | Cut cognitive load; add browser/screenshot tools (B73). |

## Duplicate system names

"Schema-Validated Tools" and "Completion Verifier" appear in more than one place in the source. This table merges their additions under one row each.

## Note

Bottleneck counts in the source plan were not verified. Check before use.
