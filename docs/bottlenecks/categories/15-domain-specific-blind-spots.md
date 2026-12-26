# Category 15: Domain-Specific Blind Spots

## B73 · Visual/UI Verification Gap — HIGH

- For frontend work, the agent cannot see rendered output. UI bugs are guessed from code.
- Responsive layout breaks, overlaps, broken interactions, and visual regressions stay unseen without screenshot or browser tools.
- Fix: add browser and screenshot tools to the verification step.

## B74 · Concurrency/Race Condition Blindness — MEDIUM-HIGH

- Agent cannot reason reliably about timing: async, threads, shared mutable state, deadlocks, event order.
- Produces code that passes serial tests and fails under load.
- Fix: add concurrency analysis to the security/verification scanner.

## B75 · Supply Chain Security Blindness — MEDIUM-HIGH

- Beyond B40: agent installs packages without checking origin, typosquatting risk, known CVEs, or license fit.
- Adds supply-chain attack risk.
- Fix: dependency audit before install. Check name, origin, known vulns, license.
