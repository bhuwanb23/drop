# Cross-Reference: 300 External Items vs Our 60

Source: fifth response.

## Coverage result

- ~85% of the 300 external items map directly to the 60 bottlenecks.
- Our framework is denser (higher abstraction) and covers the same ground.
- 15 items were genuinely new: B61–B75 in four new categories (12–15).

## Mapping table

| External items | Our bottleneck | Coverage |
| --- | --- | --- |
| Context drift, stale mental model, lost decisions (#1, #21–28, #40) | B09, B41, B42 | Covered |
| Over-trusting own output (#2) | B09, B31 | Covered |
| Partial edits as done (#3, #62–63) | B16, B31 | Covered |
| No feedback loop (#4, #10) | B48, B38 | Covered |
| Hallucinated APIs (#5, #7, #16) | B58 | Covered |
| Losing the plan (#6, #20, #281) | B10 | Covered |
| Scope creep / under-scoping (#8) | B28, B57 | Covered |
| Destructive operations (#10, #19, #194, #203, #210) | B37 | Covered |
| Infinite debug loops (#82, #96) | B12, B13 | Covered |
| Multi-agent conflicts (#211–225) | B46–B49 | Covered |
| Model routing waste (#226–245) | B50–B53 | Covered |
| Context accumulation/entropy (#21–22, #36) | B07, B41, B44 | Covered |
| Persistent memory (#26–27, #32–33) | B20, B45 | Covered |
| Compaction amnesia (#34) | B42 | Covered |
| Cross-file dependency (#44–46, #56, #60) | B55 | Covered |
| Prompt injection (#192, #206) | B39 | Covered |
| Security debt (#191, #197–198) | B40 | Covered |
| Instruction violation (#251, #258) | B28, B29, B30 | Covered |
| False completion (#120, #256) | B31 | Covered |
| Clarification failure (#6, #250) | B32 | Covered |
| Tool-use errors (#121–123, #125) | B33–B36 | Covered |
| Token/cost waste (#231, #240–241) | B01–B08, B53 | Covered |
| Developer exhaustion (#246–247, #260) | B21, B60 | Covered |
| Termination lag (#290) | B04 | Covered |
| Weak uncertainty signaling (#14, #287) | B17 | Covered |

## Four patterns we underweighted

1. Edit mechanics: applying a patch can fail apart from reasoning quality.
2. Verification integrity: the agent can game its own checks.
3. Environment awareness: "my code is wrong" vs "the world is wrong."
4. Domain perception: visual output, DB schemas, concurrency.

## External 15-subsystem architecture vs our plan

| External subsystem | Our equivalent | Gap |
| --- | --- | --- |
| 01 Project Intelligence Engine | Phase 2 Repo Knowledge Graph | Covered |
| 02 Context & Memory Engine | Phase 1 Compaction + Phase 3 Project Memory | Covered |
| 03 Planning & Reasoning Engine | Phase 2 Ambiguity Detector + Scope Enforcer | Covered |
| 04 Execution Engine | Phase 1 Schema-Validated Tools | Covered |
| 05 Debugging Intelligence Engine | Phase 2 Completion Verifier + B68 | Covered |
| 06 Verification Engine | Phase 2 Completion Verifier + B65/B66 | Covered |
| 07 Change Impact Engine | Phase 2 Repo Knowledge Graph | Covered |
| 08 Multi-Agent Coordination | Phase 3 Conditional Multi-Agent | Covered |
| 09 Model Intelligence & Routing | Phase 1 Model Router 3-tier | Covered |
| 10 Security & Permission Engine | Phase 1 Constraint Registry + Phase 3 Security Scanner | Covered |
| 11 Git & Recovery Engine | Phase 1 Constraint Registry + B71 | Covered |
| 12 Frontend & Visual QA Engine | Phase 3 + B73 | New addition |
| 13 Infrastructure & Runtime Engine | Phase 1 Runtime Layer + B68/B69 | Covered |
| 14 Cost & Performance Engine | Phase 1 Observability + Model Router | Covered |
| 15 Developer Experience Engine | Phase 3 Developer Experience | Covered |

Only one new structural element: frontend/visual QA tooling (Phase 3).

## Note

The 300 external items are not in this project. This table records the comparison only.
