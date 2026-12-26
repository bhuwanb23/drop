# Layer 10 — Edit Integrity Layer (EIL)

Image: [PNG](../images/layer-10-edit-integrity.png) · [SVG](../images/layer-10-edit-integrity.svg)

Purpose: wrap every `write_file` so the edit is safe, matches the file, keeps style, and ships no placeholder.

```mermaid
flowchart TB
  W["write_file request"] --> S0["Stage 0: Derived file? (lockfile, generated)"]
  S0 --> S1["Stage 1: Freshness hash vs last read"]
  S1 --> S2["Stage 2: 6-step fuzzy match cascade"]
  S2 --> S3["Stage 3: Style normalization (modified lines)"]
  S3 --> S4["Stage 4: Placeholder scan (diff-scoped)"]
  S4 --> S5["Stage 5: Update read cache + graph + trace"]
  S5 --> OK["Write applied"]
  S0 -->|derived| REDIR["Block edit, point to the source file"]
```

## Stages

| Stage | Job | Bottleneck |
| --- | --- | --- |
| 0 Derived file check | Detect generated or lock files; redirect to source | B63 |
| 1 Freshness | Compare file hash to last-read hash; force re-read if stale | B61 |
| 2 Fuzzy edit | exact -> whitespace -> quotes -> context -> AST anchor; parse before write | B61 |
| 3 Style | Formatter on changed lines only; naming check | B62 |
| 4 Placeholder scan | TODO, stubs, fake secrets, empty catches, assertion-free tests | B64 |
| 5 Post-edit | Refresh cache, reindex graph, log diff | B61 |

## Rules

- Parse before write. Never write broken syntax.
- A BLOCKER placeholder cannot pass the completion gate.
- Derived files are edited via their source, not directly.

## Details

`../../../solutions/12-edit-mechanics-quality/shared-edit-integrity.md`
