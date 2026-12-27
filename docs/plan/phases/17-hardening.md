# Phase 17 — Hardening, Benchmarking, Polish

Goal: the agent passes all gates, scores on SWE-bench, and is ready for real use.

| Sub-phase | What gets built |
| --- | --- |
| 17.1 | Full test suite: unit tests for all parts, integration tests for all layers, 5 adversarial tests |
| 17.2 | Recorded session replay: 10 curated sessions. Harness decisions are asserted as fixed values. |
| 17.3 | SWE-bench harness: 50-task subset runner. Measure solve rate, cost, turn count. |
| 17.4 | Performance profiling: cold start under 500 ms, index under 30 s, compaction under 50 ms, small reindex under 1 s |
| 17.5 | Binary size work: `strip = "symbols"`, `lto = "thin"`, target under 50 MB release binary |
| 17.6 | Error message polish: every BLOCKER and WARN gives a plain explanation and a specific fix |
| 17.7 | `agent config init` wizard: detects Ollama, detects models, writes config |
| 17.8 | Docs: `README.md`, `ARCHITECTURE.md`, `--help` text for all CLI commands |
| 17.9 | v0.1.0 gate check: all 9 success criteria from P3 must pass |

## Phase 17 gate (ship gate)

- All 9 P3 success criteria pass.
- SWE-bench 50-task subset: at least 25 solved (source target).
- `cargo test --workspace` is clean.
- `cargo clippy -D warnings` is clean.

## Related files

- `../README.md` — plan overview.
- `../../spec/release-criteria.md` — P3 checklist.
- `../../spec/testing.md` — test plan.
