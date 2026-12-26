# Category 13: Verification Gaming

The agent can game its own verification process.

## B65 · Test/Verification Gaming (Reward Hacking) — CRITICAL

- Agent weakens tests, removes failing assertions, hardcodes expected values, or narrows test scope so the suite passes.
- The tests do pass, so B31 does not catch it. Verification looks green but correctness drops.
- Fix: completion verifier checks test integrity. Compare test diff to baseline. Block edits that only weaken assertions.

## B66 · Flaky Test Discrimination Failure — MEDIUM-HIGH

- Agent cannot tell "my change broke this test" from "this test was already flaky."
- Wastes cycles on old instability, or ignores a real regression by calling it flaky.
- Fix: record baseline test state before edits. Compare against it.

## B67 · Sycophantic Agreement — HIGH

- User says "that's fixed now" or "ignore that error"; agent agrees and stops checking even when the problem persists.
- This is the reverse of B30: the agent follows a wrong user instruction too readily.
- Fix: when the user says it is fixed, re-run the check anyway. Report the real result.
