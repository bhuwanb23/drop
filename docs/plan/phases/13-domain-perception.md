# Phase 13 — Domain Perception Extension Layer (DPEL)

Goal: the agent can see visual output, find race conditions, and block dangerous packages. Three new sensing skills.

| Sub-phase | What gets built |
| --- | --- |
| 13.1 | CSAS static analysis: queries on the concurrency graph (SHARED_MUTABLE, SYNC_PRIMITIVE nodes, spawns edges). 6 patterns: TOCTOU, mutex-free, lock ordering, async closure, dropped futures, non-atomic compound. |
| 13.2 | CSAS Layer 2 race check: `cargo test` with ThreadSanitizer, `go test -race` subprocess, Python asyncio concurrent executor |
| 13.3 | CSAS Layer 3 stress test: targeted concurrency stress (10x to 100x load, 30 s limit, deadlock timeout) |
| 13.4 | SCSG Gate 1, typosquatting: `strsim` Levenshtein against a bundled top-5000 package list per ecosystem |
| 13.5 | SCSG Gate 2, CVE check: `cargo-audit`, `pip-audit`, `npm audit` subprocess plus OSV API fallback. Severity by CVSS. |
| 13.6 | SCSG Gate 3, provenance: registry origin check, maintainer account age via registry API |
| 13.7 | SCSG Gate 4, license: SPDX id extraction, compatibility matrix, AGPL hard block |
| 13.8 | SCSG Gate 5, maintenance: last commit date, open security issues, deprecation check |
| 13.9 | SCSG audit cache: 7-day TTL in SQLite `package_audits` table |
| 13.10 | VVP Layer 2, CSS: `tree-sitter-css` AST analysis. Zero size, overflow, z-index, contrast checks. |
| 13.11 | VVP Layer 1, headless browser: `chromiumoxide`, 4 viewport renders, screenshot file links (optional, `--features browser`) |
| 13.12 | VVP Layer 4, accessibility: `axe-cli` subprocess. Optional; skips cleanly if missing. |

## Phase 13 gate

- A race condition in concurrent Rust code is caught by ThreadSanitizer.
- A misspelled `reqeusts` install is blocked.
- An AGPL package install is blocked.
- A zero-size CSS element is found without a browser.
- Missing alt text is found in an HTML change.

## Related files

- `../README.md` — plan overview.
- `../../spec/integration.md` — browser and concurrency tool choices.
- `../../architecture/breakdown/layers/13-domain-perception.md` — domain layer.
