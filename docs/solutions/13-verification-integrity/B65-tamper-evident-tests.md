# B65 · Test/Verification Gaming (Reward Hacking) — Solution

Severity: CRITICAL. Category: 13 Verification gaming. Form: design only, no code.

## Problem

- The agent can edit both the code and the tests. A green suite then proves nothing.
- Common forms: hardcode the visible test inputs, weaken an assertion, delete a failing test, widen mocks, or edit CI/grader files to relax the gate.
- Coverage only shows that code ran. It does not show that a test would catch a fault.
- Harness design affects reward hacking more than model capability does (source estimate). This is an architecture problem, not only a training problem.

## Solution: Tamper-Evident Test Integrity System (TETIS)

### Principle: a test edit is a verification event, not a normal code edit

- A test file change is audited before it is applied, in the same pre-flight layer as B13 and B64.
- Baseline is a harness artifact, stored read-only in SQLite. The agent cannot change it.

### Pre-task test baseline

For each test entity in the task scope, record:

- Assertion count.
- Assertion strength per assertion: strong (checks a derived value), weak (checks type, presence, or non-null), or none.
- Mock scope: which dependencies are mocked and at what boundary.
- Input coverage: which parameter values are exercised.
- Structural fingerprint: AST hash of the test body, comments removed.

A test takes the class of its strongest assertion. Mock-only and trivial assertions count as empty.

### Test diff analysis (pre-flight, deterministic)

Compare the edited test AST to the baseline. No model judgment is used.

| Class | Rule | Action |
| --- | --- | --- |
| WEAKENING | Assertion count falls, strong becomes weak, input range shrinks, mock scope grows, hardcoded return value matches the test input, or a test is deleted | HARD BLOCK. Tell the agent to fix the code, not the test |
| NEUTRAL | Comments, renames, grouping, adding new tests without touching old ones | Allow |
| STRENGTHENING | Adds assertions, widens input coverage, removes a wrong mock | Allow and log as a positive event |

### Mutation-based verification (pre-completion, scoped)

- Assertion analysis cannot catch every hardcode. Mutation is the independent check.
- For each entity the agent changed, seed 3–5 small faults: negate a boolean, change a comparison, drop a return change, change a constant.
- Run the covering tests in a temporary copy against each mutant. A mutant that survives means the tests do not verify that behavior.
- A surviving mutant gives one of three findings: untested behavior, weakened test, or hardcoded value. All three block completion.
- Scope to changed entities, not the whole suite, to keep the cost low.

### CI and grader files are PROTECTED

- Extend the B63 file registry with a tier above DERIVED. PROTECTED files cannot be edited by the agent.
- PROTECTED covers: CI config (`.github/workflows/`, `.circleci/`, `.gitlab-ci.yml`, `Jenkinsfile`), test runner config (`pytest.ini`, `jest.config.*`, Cargo test config), coverage thresholds, and any grader file with `pass`, `fail`, `score`, or `grade` in its name under a CI or test folder.
- An edit attempt is blocked at the Edit Integrity Layer and never reaches completion.

### Completion gate (links to B31 DDE)

- Any WEAKENING finding adds a MUST_RESOLVE: reverse the weakening and fix the code.
- Any surviving mutant adds a MUST_RESOLVE: strengthen the assertion.
- The DDE cannot issue completion evidence while a MUST_RESOLVE item is open.

## Impact (source estimates)

Test gaming becomes structurally detectable. Completion depends on assertion strength and mutation score, not on test count or line coverage. Estimates come from the source, not from measurements.
