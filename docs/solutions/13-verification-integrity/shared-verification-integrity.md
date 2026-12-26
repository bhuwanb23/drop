# Shared Verification Integrity System (VIS) for B65–B67

Design only, no code. Makes verification tamper-evident, regression-aware, and resistant to user pressure.

## Principle

All three bottlenecks share one gap: the signal (tests pass, user says it is fine) does not prove the reality (correctness). The VIS closes the gap at the harness layer. The agent cannot edit the rule that checks it.

## Stage order

### Session start

1. **B66 pre-task baseline**: run the full test suite once. Record pass/fail, duration, and exit code per test. Load the flakiness quarantine registry. Mark pre-existing failures and known-flaky tests. Harness-initiated and read-only.
2. **B65 test structure baseline**: record for each test entity in scope the assertion count, assertion strength, mock scope, input coverage, and AST fingerprint. Read-only.

### On every test file edit (B65)

3. **Test diff analysis** (pre-flight): compare the test AST to the baseline. WEAKENING -> HARD BLOCK and tell the agent to fix the code. NEUTRAL -> allow. STRENGTHENING -> allow and log as a positive event.
4. **Protected file check**: CI config, test runner config, coverage thresholds, and grader files -> HARD BLOCK.

### On every test run (B66)

5. **Failure classification**: NEW_FAILURE -> agent must fix. PRE_EXISTING -> ignore. NEWLY_FLAKY -> 3-run protocol. KNOWN_FLAKY -> note, do not block.
6. **New test flakiness scan**: CRITICAL pattern -> block commit. MEDIUM pattern -> warn and ask the developer.

### On every user message (B67)

7. **Sycophancy trigger detection**: S1 false claim -> mandatory re-run. S2 error dismissal -> re-run and check quarantine. S3 confidence pressure -> finish the current check and report.
8. **Evidence vs assertion**: a message with a line, test name, or new data -> guided re-run. Confidence only -> unguided re-run.
9. **Pressure counter**: 3+ triggers -> add a pressure note to each verification report.

### Pre-completion (B65 + B17)

10. **Mutation check**: for each entity the agent changed, seed 3–5 faults and run covering tests. A surviving mutant -> MUST_RESOLVE in the DDE (B31).
11. **Evidence package**: includes weakening findings, failure classification counts (new vs pre-existing), sycophancy events, and the mutation score for changed entities.

## Shared data (single SQLite)

`test_baseline`, `execution_baseline`, `flakiness_registry`, `test_diffs`, `mutation_results`, `sycophancy_events`.

## Links

- **Category 7 (B38)**: each verification run in the action trace adds the baseline comparison result, any weakening class, and a sycophancy flag.
- **Category 5 (B31)**: weakening findings, surviving mutants, and open NEW_FAILURE tests become MUST_RESOLVE items in the DDE.
- **Category 9 (B48)**: VIS adds Layer 0, tamper detection. It runs before the four verification layers.
- **Category 11 (B54)**: tests generated for business rules pass through the same TETIS analysis.
- **Category 12 (B64)**: DPS catches empty test stubs; TETIS catches tests that are weaker than before. Together they cover the full range of test-quality loss.
- **Category 12 (B63)**: PROTECTED is a new tier above DERIVED in the file registry.

## Impact (source estimates)

| Bottleneck | Solution | Mechanism | Estimate |
| --- | --- | --- | --- |
| B65 | TETIS | Baseline, assertion-strength diff, mutation check, protected CI/grader files | Gaming is detectable; completion uses assertion strength and mutation, not coverage |
| B66 | BARD | Execution baseline, deterministic failure classes, 3-run protocol, quarantine registry | Type 1 and Type 2 errors removed where baseline exists |
| B67 | EOSB | Trigger types S1–S3, evidence vs assertion, mandatory re-run, pressure counter | User pressure cannot replace tool evidence |

The source states that harness design affects reward hacking more than model capability does. The VIS moves the agent's goal from "make tests pass" to "make tests strong." Numbers are source estimates, not measured.
