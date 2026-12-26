# B48 · Verification Is Now the Bottleneck — Solution

Severity: CRITICAL. Category: 9 Multi-agent coordination. Form: design only, no code.

## Problem

- Code generation got faster. Human review did not. The queue of unreviewed PRs eats the gain.
- Anthropic: human code review has become a new bottleneck inside the company.
- Teams with high AI use: 21% more tasks done, 98% more PRs merged, but review time +91%, PR size +154%, bugs +9% (source estimates).
- Goldratt's Theory of Constraints: speeding a non-bottleneck step (writing code) does not raise system throughput while the bottleneck (review) stays the same.
- Test gap: agents change tests in only 49.6% of relevant PRs. Existing tests cover 61.5% of changed Java lines and 27% of changed Python lines. In 64.8% of Python PRs, no changed line runs under tests.
- LLM judges catch only about 40% of known issues (PR-Agent, Devin Review, Claude Code, Codex).
- AI-written tests can bake in an existing bug, or use empty asserts to raise coverage.
- Coverage is becoming theater: bloated, untargeted tests that were never mutation-tested.

## Solution: Four-Layer Verification Stack (4LVS)

Goal: human review becomes the rarest step, not the universal bottleneck. Each layer catches a different class of problem before the next one.

### Layer 1: Pre-edit gates (before commit)

Runs inside the harness (B13, B40): syntax, lint on changed lines, SAST for common bugs (SQL injection, hardcoded secrets, missing auth), typecheck. No human sees a PR with SQL injection.

### Layer 2: Coverage verification (right after editing)

The goal is not "run the tests". It is "check the right tests exist".

1. Find changed entities with no covering test. Uses the graph; no model call.
2. Decide if a test is required:
   - Has callers (part of the real flow) -> must have coverage.
   - Utility with no callers -> coverage optional.
3. Check that agent-written tests are real:
   - At least one assertion.
   - Assertion checks a real value, not `assert True` or `is not None`.
   - Mutation sanity check: inject one known change into the function and confirm the test fails. Targeted, about 500ms, not a full mutation suite. This catches tests that lock in a bug.

### Layer 3: Regression gate (before the PR opens)

- Run the full test suite, not only the targeted tests used during editing.
- Catches side effects on existing behavior.
- Run the semantic conflict detector: any changed entity that conflicts in meaning with recent changes, even with a clean text diff. Important with parallel agents.
- This is the final authoritative pass before human review. PEVG scores during editing; this gate decides.

### Layer 4: Risk-stratified human review

Deterministic routing from evidence already collected (PEIM impact map B15, SAST findings, coverage delta, graph fanout). No LLM judgment.

| Path | When | What the reviewer sees |
| --- | --- | --- |
| Auto-approve | Passed layers 1–3, narrow scope, full coverage, low-risk profile (no security files, no interface change, no cross-module deps). About 40–60% of small agent PRs | Nothing |
| Lightweight review | Named concern: interface change with small fanout, low coverage after tests, MEDIUM SAST warning | Only the highlighted concern, not the whole diff. 2–5 min |
| Full review | Broad interface change, security files, DB migration, cross-module design change, HIGH or CRITICAL SAST finding | Full diff |

## Impact (source estimates)

- Test changes in PRs: 49.6% -> target >90%.
- Zero-coverage Python PRs: 64.8% -> target <10%.
- Review load: 40–60% of routine PRs auto-approved; senior time goes to risky changes.
- Do not rely on LLM judges; use deterministic gates.
