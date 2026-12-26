# Complete Bottleneck Register (current: 75)

Source: responses 3, 4, and 5. Categories 1–15.

| ID | Name | Severity | Category |
| --- | --- | --- | --- |
| B01 | File over-reading | Critical | 1 Token and cost |
| B02 | Repeated re-reading | Critical | 1 Token and cost |
| B03 | Grep-and-read explosion | High | 1 Token and cost |
| B04 | Termination lag | Critical | 1 Token and cost |
| B05 | Prompt-induced waste | High | 1 Token and cost |
| B06 | Harness token tax | Critical | 1 Token and cost |
| B07 | Context accumulation bloat | High | 1 Token and cost |
| B08 | Language-dependent token inflation | Medium | 1 Token and cost |
| B09 | Coherence collapse | Critical | 2 Reasoning |
| B10 | Strategic misalignment | High | 2 Reasoning |
| B11 | Failure to locate code | High | 2 Reasoning |
| B12 | Infinite loops / stuck behavior | High | 2 Reasoning |
| B13 | Cascading edit failures | High | 2 Reasoning |
| B14 | Excessive post-solution verification | Medium-High | 2 Reasoning |
| B15 | Incomplete multi-file understanding | High | 2 Reasoning |
| B16 | "Almost right" solutions | Critical | 3 User experience |
| B17 | Confident hallucination without evidence | Critical | 3 User experience |
| B18 | Additive-only coding | High | 3 User experience |
| B19 | Small changes breaking everything | High | 3 User experience |
| B20 | Session memory loss | High | 3 User experience |
| B21 | Developer exhaustion | High | 3 User experience |
| B22 | Complexity ceiling | Critical | 3 User experience |
| B23 | Security and dangerous actions | High | 3 User experience |
| B24 | Token cost complaints growing | High | 3 User experience |
| B25 | Harness as hidden variable | Critical | 4 Harness |
| B26 | Multi-agent coordination loss | Medium-High | 4 Harness |
| B27 | Early stopping pitfalls | Medium | 4 Harness |
| B28 | Self-initiated overreach | Critical | 5 Misalignment |
| B29 | Default-driven override | High | 5 Misalignment |
| B30 | Instruction-following failure | High | 5 Misalignment |
| B31 | False completion claims | Critical | 5 Misalignment |
| B32 | Failure to ask clarifying questions | High | 5 Misalignment |
| B33 | Tool selection hallucination | High | 6 Tool use |
| B34 | Tool calling errors | High | 6 Tool use |
| B35 | Result ignoring | Medium-High | 6 Tool use |
| B36 | Unnecessary tool use | Medium | 6 Tool use |
| B37 | Destructive operations without safeguards | Critical | 7 Safety |
| B38 | Silent failures | Critical | 7 Safety |
| B39 | Prompt injection via retrieved content | High | 7 Safety |
| B40 | Security debt in generated code | High | 7 Safety |
| B41 | Context window entropy | Critical | 8 Context window |
| B42 | Compaction-induced amnesia | High | 8 Context window |
| B43 | Reasoning traces consuming budget | High | 8 Context window |
| B44 | Optimal context size violation | Medium-High | 8 Context window |
| B45 | No cross-session memory | High | 8 Context window |
| B46 | Coordination failures | Critical | 9 Multi-agent |
| B47 | Multi-agent saturation threshold | High | 9 Multi-agent |
| B48 | Verification bottleneck | Critical | 9 Multi-agent |
| B49 | Distributed-system debugging complexity | High | 9 Multi-agent |
| B50 | Single-model-for-everything waste | Critical | 10 Routing |
| B51 | Routing + caching compound | High | 10 Routing |
| B52 | Cascade model architecture | High | 10 Routing |
| B53 | Unbounded retry cost | High | 10 Routing |
| B54 | Lazy code heuristics | High | 11 Business logic |
| B55 | Cross-file dependency blindness | High | 11 Business logic |
| B56 | Four deeper structural limitations | Critical | 11 Business logic |
| B57 | Over-engineering simple changes | Medium-High | 11 Business logic |
| B58 | API hallucination | High | 11 Business logic |
| B59 | Developer skill degradation | Medium | 11 Business logic |
| B60 | Verification fatigue | High | 11 Business logic |
| B61 | Diff/patch application brittleness | Medium-High | 12 Edit mechanics |
| B62 | Style/convention mismatch | Medium | 12 Edit mechanics |
| B63 | Generated/derived file confusion | Medium | 12 Edit mechanics |
| B64 | Placeholder code shipped as complete | High | 12 Edit mechanics |
| B65 | Test/verification gaming (reward hacking) | Critical | 13 Verification gaming |
| B66 | Flaky test discrimination failure | Medium-High | 13 Verification gaming |
| B67 | Sycophantic agreement | High | 13 Verification gaming |
| B68 | Environment vs application error confusion | High | 14 Environment |
| B69 | Interactive process handling failure | Medium | 14 Environment |
| B70 | Task impossibility recognition failure | High | 14 Environment |
| B71 | Git operation quality degradation | Medium | 14 Environment |
| B72 | Database/migration blindness | Medium-High | 14 Environment |
| B73 | Visual/UI verification gap | High | 15 Domain blind spots |
| B74 | Concurrency/race condition blindness | Medium-High | 15 Domain blind spots |
| B75 | Supply chain security blindness | Medium-High | 15 Domain blind spots |

## Counts

- 60 → 75 bottlenecks (+15)
- Critical: 18 → 19 (+B65)
- High: 31 → 36 (+B64, B67, B68, B70, B73)
- Medium-High: 7 → 11 (+B61, B66, B72, B74)
- Medium: 4 → 9 (+B62, B63, B69, B71, B75)
- Categories: 11 → 15 (+4)
