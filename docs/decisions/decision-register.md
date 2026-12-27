# Decision Register

Keep decisions separate from ideas.

Last update: response 21 closed D03–D11. See `../spec/README.md` for the full spec.

| ID | Decision | Status | Resolution |
| --- | --- | --- | --- |
| D01 | Build an efficiency-first coding agent | Chosen | — |
| D02 | Optimize verified engineering outcomes, not token count alone | Chosen | — |
| D03 | Investigate JCode as the foundation | Closed: No | JCode is not open source. Use as a benchmark only. Build from scratch. |
| D04 | Integrate GitNexus or an equivalent graph tool | Closed: build in Rust | Knowledge Layer (B01–B03) is specified. `tree-sitter` + SQLite + Louvain = our own graph tool. |
| D05 | Adopt a DeepSeek-inspired harness | Closed: concept only | PHA is our harness. No DeepSeek code. |
| D06 | Implement a Prime Loop-inspired execution engine | Closed: our SIM | The 7-check per-turn SIM loop is the engine. No external Prime Loop. |
| D07 | Use multiple specialized models | Closed: Yes | Three agent tiers (Tier-1/2/3) via Ollama, picked by hardware. See `../technologies/ollama-model-tiers.md`. |
| D08 | Implement persistent experience-based learning | Deferred to v2 | GAPMS covers learning within a project. Cross-project learning needs a separate embedding store. Post-MVP. |
| D09 | Support multi-agent execution | Chosen (design only) | CMAA gates in `../solutions/09-multi-agent-coordination/`. |
| D10 | Select implementation language and deployment architecture | Closed: Rust + Ollama | One Rust workspace, 9 crates, local Ollama models, one binary. See `../technologies/rust-ollama-stack.md`. |
| D11 | Define benchmark baselines and acceptance thresholds | Closed | Table below. |

## D11 benchmark baselines

All numbers are source estimates. No measurement was made.

| Metric | Baseline | Target | Measurement |
| --- | --- | --- | --- |
| Solve rate | ~50% SWE-bench Verified | ≥ 55% | SWE-bench Verified eval suite |
| Cost per solved task | ~$0.80 cloud | $0 (local Ollama) | Zero API cost by design |
| Edit application accuracy | 86% (`str_replace`) | ≥ 99% | RFEE on 50 real edit scenarios |
| Governance decay violations | 59% after compaction | 0% | PinnedBuffer unit test |
| False completion rate | ~40% without DDE | ≤ 5% | 20-task completion audit |
| Flaky-chasing turns | Untracked | 0 | BARD classification accuracy test |
| Interactive prompt hangs | Common | 0 | PECL transformation coverage test |
| Supply chain CVE installs | Untracked | 0 | SCSG gate unit tests |

For each decision, record: evidence, alternatives, trade-offs, final reason, and the conditions that would make us reconsider it.
