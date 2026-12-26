# Complete Solution Map — All 75 Bottlenecks

Design-only map of every solution layer to its bottleneck IDs. Built from the final Category 15 response. No code.

| Layer | Component | Bottlenecks | Solution folder |
| --- | --- | --- | --- |
| Knowledge Layer | GCD, ReadCache, hybrid retrieval | B01–B03, B55 | `solutions/01-token-and-cost/` |
| Session Intelligence Monitor | 8-check per-turn pipeline | B04, B09–B15 | `solutions/02-reasoning-and-intelligence/` |
| Phased Harness Architecture | PHA 4 phases, scoped tool schemas | B25, B05–B08 | `solutions/04-harness-and-infrastructure/` |
| Context Sovereignty Layer | CSL, PinnedBuffer, structured gist, GAPMS | B41–B45 | `solutions/08-context-window-engineering/` |
| Tool Reliability Layer | TRL 7-stage validation | B33–B36 | `solutions/06-tool-use-failures/` |
| Safety Enforcement Layer | SEL, SCCAG, ISGC, DDCIP, OATSV | B37–B40 | `solutions/07-safety-and-operations/` |
| Intent Alignment Layer | IAL, RBAA, HCR, IAPAV, DDE, GIAD | B28–B32 | `solutions/05-developer-agent-misalignment/` |
| Cost Governance Layer | CGL, PAMR, CPRA, EGCE, LBEA | B50–B53 | `solutions/10-model-routing-economics/` |
| Business Logic Layer | CFPP, DFPEP, MVEP, AEVL, SPCP, VLRA | B54–B60 | `solutions/11-business-logic-domain/` |
| Edit Integrity Layer | EIL, RFEE, FFSE, DFRSR, DPS | B61–B64 | `solutions/12-edit-mechanics-quality/` |
| Verification Integrity System | TETIS, BARD, EOSB | B65–B67 | `solutions/13-verification-integrity/` |
| Environment & Process Control | ESCE, PECL, FPIDS, GDES, SAMI | B68–B72 | `solutions/14-environment-process/` |
| Domain Perception Extension | VVP, CSAS, SCSG | B73–B75 | `solutions/15-domain-specific-blind-spots/` |
| Multi-Agent Coordination | CIA, CMAA, VFEP, DTAMA | B46–B49 | `solutions/09-multi-agent-coordination/` |
| User Experience Systems | MSCCP, ERCP, DAEP, SSBD, ESPM, MACP, GHTDE, TAAS, CTUD | B16–B24 | `solutions/03-user-experience/` |

## Smaller views

See `breakdown/README.md` for one file per layer, one per phase (ORIENT, PLAN, EXECUTE, VERIFY), and four flow diagrams.

## Next phase (per source)

Implementation in Rust as a single binary with `.agent/agent.db`, validated against the benchmark baselines in D11. No implementation has started.
