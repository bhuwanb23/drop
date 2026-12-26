# B16 · "Almost Right" Solutions — Solution

Severity: CRITICAL. Category: 3 User experience.

## Problem

- 66% of developers name "almost right but not quite" as their top frustration.
- 96% do not fully trust AI code correctness.
- 38% say reviewing AI code is harder than reviewing human code.
- Root cause: the agent shows speculation with the same certainty as verified work.

## Solution: Graduated Confidence Disclosure Protocol (GCDP)

Show confidence at each decision point as a structured signal from evidence, not a feeling.

### Confidence report

- overall score 0..1
- evidence: tests pass, tests exist, lint clean, types valid, pattern matched, spec clear, single approach
- uncertainty zones: location, reason, severity (guess | assumption | trade-off), alternative
- disclosure level: VERIFIED | HIGH | MODERATE | SPECULATIVE

### Compute from objective signals (not model self-rating)

| Signal | Weight |
| --- | --- |
| covering tests pass | 0.35 |
| covering tests exist but fail | 0 |
| no tests at all | 0.10 |
| lint clean | 0.10 |
| typecheck clean | 0.15 |
| follows codebase patterns | 0.15 |
| spec unambiguous | 0.15 |
| only one reasonable approach | 0.10 |

Levels: >=0.85 VERIFIED, >=0.65 HIGH, >=0.40 MODERATE, else SPECULATIVE.

### What the developer sees

- VERIFIED: tests pass, types check, lint clean; list changed entity and test result.
- HIGH: tests pass but limited coverage; name the untested case and the pattern copied.
- MODERATE: list assumptions and lines to review.
- SPECULATIVE: state the approach taken, the alternative, and why one was picked; offer the other.

### Decision point surfacing

- If exactly one approach: proceed.
- If two or more: do not pick silently. Ask one question with options, trade-offs, and a recommendation with reason.

Rule: asking looks like failure to the agent, but looks like competence to the developer. Reward asking at real decision points; penalize silent guessing.

## Integration

- Uses B04 PEVG signals for evidence.
- Uncertainty zones map to B15 impact map gaps.
- Pattern matching uses B01 graph.

## Impact

Makes uncertainty visible. Cuts review time and builds trust.
