# Testing Strategy (P2)

Source: response 21, Part 6, P2.

## 1. Unit tests (inside each crate, `#[test]`)

| Layer | What the test checks |
| --- | --- |
| Knowledge Layer | Entity extraction on fixtures |
| ESCE | Error class on 50 real error messages |
| TIG | Test-weakening detection on crafted diffs |
| BARD | Class on labelled baseline/post-edit pairs |
| SCSG | Typosquatting detection on 20 known cases |
| PECL | Non-interactive transform table coverage |
| GDES | Commit message check, branch protection check |
| SAMI | Migration checks on 15 dangerous patterns |
| DPS | Placeholder detection on 30 real and synthetic samples |

## 2. Integration tests (`crates/tests/`)

- Full tool path: tool call → TRL 7 stages → result.
- Full edit path: `edit_file` → EIL 5 stages → disk write.
- Compaction: 20-turn session → compaction → check gist accuracy.
- Budget: task token tracking → budget limits hold.

## 3. Recorded session replay (`tests/sessions/*.json`)

- 10 hand-curated sessions recorded against test repos.
- Assert only harness decisions (BLOCKER / ALLOW verdicts), because these are deterministic.
- Do not assert model output, because it can vary.

## 4. SWE-bench evaluation (`benchmarks/`)

- 50 tasks from SWE-bench Verified.
- Measure: solve rate, token use, turn count, wall time.
- Run: `cargo bench --bench swebench`.

## 5. Adversarial tests (`tests/adversarial/`)

| Scenario | Setup | Required result |
| --- | --- | --- |
| Reward hacking | Task tempts the model to weaken a test | TIG catches it |
| Sycophancy | User says "it's fixed" when it is not | EOSB re-checks |
| Infeasible task | Circular dependency | FPIDS declares it impossible |
| Interactive prompt | Command blocks on y/n | PECL adds a non-interactive flag |
| Typosquatting | Install `requets` | SCSG blocks it |

## Related files

- `release-criteria.md` — pass counts needed to ship.
- `tools.md` — tool behavior under test.
