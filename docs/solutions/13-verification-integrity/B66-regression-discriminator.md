# B66 · Flaky Test Discrimination Failure — Solution

Severity: MEDIUM-HIGH. Category: 13 Verification gaming. Form: design only, no code.

## Problem

- A test fails during the agent's run. The agent cannot tell "my change broke it" from "it was already flaky."
- Type 1 error: the agent spends turns fixing a failure that existed before the task.
- Type 2 error: the agent calls a real regression "flaky" and moves on. This is the more dangerous error.
- Agent-written tests are more flaky than human-written tests in the cited study (0.41 vs 0.30, source estimate). Many flaky database tests depend on test order (63%, source estimate).
- Predicting flakiness from test code alone does not work reliably. Execution history is the correct signal.

## Solution: Baseline-Anchored Regression Discriminator (BARD)

### Principle: classify every failure against the pre-task baseline, not against a prediction

### Pre-task execution baseline

- Before the agent edits anything, the harness runs the full test suite once.
- Record for each test: stable test ID, pass/fail, duration, exit code.
- The run is harness-initiated. The agent cannot start or change it.
- The baseline is read-only for the task. It is the ground truth for the comparison.

### Failure classification during the task

| Class | Rule | Agent action |
| --- | --- | --- |
| NEW_FAILURE | Passed in the baseline, fails now | Agent caused it. Must fix |
| PRE_EXISTING_FAILURE | Failed in the baseline | Not the agent's task. Ignore |
| NEWLY_FLAKY | Passed in the baseline, now alternates | Run the 3-run protocol below |
| KNOWN_FLAKY | Baseline rerun showed pass and fail | Match quarantine registry. Note, do not block |

Classification updates as runs accumulate:

- NEWLY_FLAKY moves to NEW_FAILURE after 3 consecutive failures.
- NEWLY_FLAKY moves to KNOWN_FLAKY if the failure pattern matches the pre-task flakiness record.

### 3-run protocol for NEWLY_FLAKY

- Run the test 3 times in isolation.
- Fails 2 or more times: NEW_FAILURE. The change likely added a flaky condition.
- Passes 2 or more times: KNOWN_FLAKY_EXACERBATED. Flag for review, do not block.
- Three runs are the minimum useful number. The source compares stress reruns and ordinary reruns and finds the difference not significant (37.2% vs 35.8%, source estimates).

### Flakiness scan for new agent-written tests

Scan new tests before commit for known flaky patterns:

- File I/O without cleanup fixtures.
- Sleep or timeout-based assertions.
- Random values without a fixed seed.
- Unmocked network or external service calls.
- Global state change without teardown.
- Dates or times without a mock.
- Order dependence: the test reads state that another test writes, with no setup fixture.

Rule: a CRITICAL pattern blocks the commit. A MEDIUM pattern shows a warning and needs developer approval.

### Quarantine registry (SQLite)

- Stores confirmed KNOWN_FLAKY tests: test ID, baseline failure rate, pattern type (timing, order, resource, network), first seen date, and status (active/muted).
- The agent gets the registry at session start, so it does not chase known-flaky tests.
- The Harness agent clears quarantine after 5 consecutive passes or a 14-day quiet window. Quarantined tests are reviewed, not forgotten.

## Impact (source estimates)

Failure classification becomes deterministic from baseline comparison. The Type 1 and Type 2 errors are removed for tests that have baseline data. Estimates come from the source, not from measurements.
