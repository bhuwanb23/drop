# Phase 9 — Edit Integrity Layer (EIL)

Goal: every disk edit is safe. Derived files are protected. Stale content is caught. Fuzzy match recovers when exact match fails. No placeholder code ships.

| Sub-phase | What gets built |
| --- | --- |
| 9.1 | EIL Stage 0, derived file check (DFRSR): 3 signals (in-file marker, path pattern, `.gitattributes`) plus a fixed lockfile list. DERIVED means block. |
| 9.2 | EIL Stage 1, freshness check: compare file hash with last-read hash. If stale, inject current content before the edit. |
| 9.3 | EIL Stage 2, RFEE shadow buffer, 6-step cascade: exact → space-normalized → quote-normalized → fuzzy context anchor → AST-node anchor → Stage 6 failure |
| 9.4 | EIL Stage 3, style normalization (FFSE): run the formatter (rustfmt, ruff, prettier, gofmt) on changed lines only |
| 9.5 | EIL Stage 4, DPS placeholder scan: scan added diff lines only. 5 groups (SATD, stubs, hardcoded, empty handlers, weak tests). BLOCKER level. |
| 9.6 | EIL Stage 5, post-edit steps: update read cache, re-index the graph in small steps, record the diff in the action trace |

## Phase 9 gate

- `edit_file` on a derived file (`Cargo.lock`) is blocked.
- Stale content is caught and fetched again.
- Fuzzy match recovers a 20% edit that exact match would fail.
- A placeholder `todo!()` body blocks completion.
- The formatter runs on changed lines only.

## Related files

- `../README.md` — plan overview.
- `../../architecture/breakdown/layers/10-edit-integrity.md` — EIL design.
- `../../solutions/12-edit-mechanics-quality/` — B61–B64.
