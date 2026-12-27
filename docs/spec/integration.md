# Integration Issues (I1–I4)

Source: response 21, Part 5.

## I1 — Editor and client modes

| Phase | Mode | How it works |
| --- | --- | --- |
| 1 (MVP) | CLI direct | `agent run "task"` or `agent run --task-file task.md` |
| 2 | MCP server | `agent serve` exposes the agent as an MCP server. One tool: `run_task(description: string) -> TaskResult`. Works with any MCP client (Claude Desktop, Cursor, VS Code MCP extension, Zed). |
| 3 | Git hook | `agent run --hook pre-commit` as a pre-commit check |

## I2 — Browser and accessibility (VVP, B73)

All control code is Rust. External binaries are called as tools, like `rustfmt` or `git`.

| Layer | Job | Tool |
| --- | --- | --- |
| 1 | Headless render | `chromiumoxide` crate, drives system Chromium. Needs `--features browser`. |
| 2 | CSS computation | Pure Rust on parsed stylesheets |
| 3 | Visual regression | Pixel diff with the `image` crate |
| 4 | Accessibility | Shell out to `axe-cli` (Node.js) if present. If not present, skip and note it. |

Future option: replace `axe-cli` with Ferridriver when it matures.

## I3 — Concurrency testing (CSAS, B74)

CSAS does not auto-run Loom on user code. Loom needs test code written for Loom.

CSAS Layer 2 uses:

| Language | Check |
| --- | --- |
| Rust | `RUSTFLAGS="-Z sanitizer=thread" cargo test` (ThreadSanitizer) |
| Go | `go test -race` |
| Python | Test runner set up for concurrent task execution |
| JS/TS | Playwright concurrent user flows (shared with VVP) |

The agent may suggest Loom in advisory output for new concurrent Rust code. It does not run it.

## I4 — SCSG vulnerability data

Lookup order:

1. Language tool, JSON output, run as a subprocess:
   - Rust: `cargo-audit`
   - Python: `pip-audit`
   - Node: `npm audit --json`
   - Go: `govulncheck`
2. OSV API (`api.osv.dev`) via `reqwest`. Results cached in SQLite for 7 days. If the network is down (B68 Layer N), report and go on without blocking.
3. GitHub Security Advisories (`api.github.com/graphql`) for GHSA IDs. Needs `GITHUB_TOKEN` (optional). SCSG degrades without it.

Typosquatting:

- Popular package list is bundled in the binary as a compressed asset: top 5000 per ecosystem, about 200 KB compressed. It changes only when the agent is rebuilt.
- `strsim` crate gives Levenshtein distance in pure Rust, under 1 ms (source estimate).

## Related files

- `credentials.md` — I5, secrets policy.
- `../solutions/15-domain-specific-blind-spots/` — VVP, CSAS, SCSG design.
