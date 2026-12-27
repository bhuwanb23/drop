# Pre-Implementation Specification

Source: response 21, "Complete Pre-Implementation Specification". See `../research/source-log.md`.

This folder holds the closed design details: prompts, tools, data shapes, integration, build order, tests, config, and release checks. It is docs only. No code exists yet.

## Gap status from the source

| Area | Items | Source status |
| --- | --- | --- |
| Tech stack | T1–T10 | Resolved |
| Architecture | A1–A6 | Resolved |
| Decisions | D1–D4 | Closed |
| Integration | I1–I5 | Resolved |
| Process | P1–P3 | Resolved |

## File index

| File | Covers | Source part |
| --- | --- | --- |
| `prompts.md` | System and phase prompt templates (A1) | Part 3 |
| `tools.md` | 16 tool schemas and phase scope (A2) | Part 3 |
| `tdg.md` | Task Dependency Graph structs (A3) | Part 3 |
| `pevg.md` | Progress Evidence Value Gate formula (A4) | Part 3 |
| `context-gists.md` | Five compact gist types (A5) | Part 3 |
| `completion-evidence.md` | Completion evidence struct (A6) | Part 3 |
| `integration.md` | Editor modes, browser, concurrency (I1–I3) | Part 5 |
| `credentials.md` | Secrets and env rules (I5) | Part 5 |
| `config.md` | `.agent/config.toml` schema | Part 7 |
| `build-order.md` | 9-phase crate build order (P1) | Part 6 |
| `testing.md` | Test strategy (P2) | Part 6 |
| `release-criteria.md` | v0.1.0 shipping checklist (P3) | Part 6 |

## Outside this folder

- `../technologies/rust-ollama-stack.md` — Cargo workspace and dependencies.
- `../technologies/ollama-model-tiers.md` — hardware-aware model table.
- `../decisions/decision-register.md` — D03–D11 closed, with benchmark baselines.
- `../workstreams/` — research workstreams R1–R6.

## Numbers

All targets, percentages, and thresholds in this folder are source estimates. No measurement was made here.
