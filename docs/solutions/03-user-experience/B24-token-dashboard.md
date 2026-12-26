# B24 · Token Cost Complaints Growing — Solution

Severity: HIGH. Category: 3 User experience.

## Problem

- Token cost complaints rose from 8.1% to 19.1% (+11 points) in under a year.
- Fastest-growing complaint. It hurts adoption.

## Solution: Token budget transparency and cost controls

This is the user-facing surface of Categories 1–2 cost work.

### Live dashboard

- Session totals: model tokens, tool tokens, cached tokens, saved by graph, saved by cache, saved by compaction.
- Cost estimate: current vs without optimizations, percent saved.
- Per-turn list: tokens, action type, cost.

### User budgets

| Budget | Value |
| --- | --- |
| Session hard cap | 500,000 tokens |
| Warn at | 400,000 |
| At limit | pause and ask |
| simple_fix | 50,000 |
| bug_fix | 150,000 |
| feature | 300,000 |
| refactor | 500,000 |

Model preference: default fast and cheap, escalate to quality when stuck, allow user override.

### Budget enforcement

- Estimate cost of the proposed action.
- Over hard cap -> pause and ask: extend budget, save checkpoint and stop, or switch to a smaller model. Show progress percent.
- Over warn line -> inject a warning with remaining tokens.

### Cost report

Group tokens by: code reading, model reasoning, test execution, history, tool schemas, post-solution. Show the savings source for each line. Compare with a no-optimization estimate.

## Integration

- Metrics come from B01–B08 systems.
- Enforcement sits in the harness loop next to B12 loop detector.
- Cost attribution uses B17 evidence chain.
- Future B50 model routing feeds in.

## Impact

Makes savings visible. Prevents bill shock. Shows where waste remains.
