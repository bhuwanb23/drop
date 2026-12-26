# B38 · Silent Failures — Solution

Severity: CRITICAL. Category: 7 Safety and operations.

## Problem

- Agents finish workflows and return answers that look fine until the damage shows, often hours later.
- Silent failure gives no signal to automated monitors. Goal drift, context loss, quality drop produce no error code.
- Source data: non-verifying methods have 13.2–17.6% silent failures. Verifier-guided self-healing drops that to 0.0% under the tested templates.
- Verification must be part of the control loop, not a final formatting check.

## Solution: Observable Action Trace with Semantic Verification (OATSV)

### Trace entry per action (stored in SQLite, immutable)

Fields: trace_id, turn, time, action type and detail, expected_effect, actual output (capped 2000), output hash, exit code, verification status (VERIFIED | UNVERIFIED | CONTRADICTION | EMPTY), detail, tier, reversible.

### Semantic verification checks (deterministic, not model-based)

1. Empty output: no output for an action that should have some -> EMPTY.
2. Tests: 0 tests ran -> CONTRADICTION; all pass with 0 assertions -> CONTRADICTION (empty tests prove nothing); exit 0 with errors in output -> CONTRADICTION.
3. Edit: no diff after edit -> CONTRADICTION (no-op). Edit not in expected entity -> CONTRADICTION.
4. Execute: non-zero exit with no error text -> CONTRADICTION; zero exit with "error" in output -> CONTRADICTION.
5. Seam check: action crosses a component boundary and no integration test covers the seam -> UNVERIFIED.

### Route results

- VERIFIED: continue.
- EMPTY: inject warning.
- UNVERIFIED: add to session list; show in completion summary.
- CONTRADICTION: inject "silent failure detected" with action and issue. Record it. Two contradictions in 3 turns -> escalate to user (agent may be degraded).

### Completion report

Show counts: verified, unverified, contradictions. List uncovered component seams and suggested integration tests.

## Impact (source estimates)

Silent failures caught live. Zero-assertion tests blocked. Seam gaps shown. Target 0% under verifier guidance (from 13–18%).
