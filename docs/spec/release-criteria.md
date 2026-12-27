# v0.1.0 Release Criteria (P3)

Source: response 21, Part 6, P3. All items must pass before the first release. Times and counts are source estimates.

## Build and lint

- [ ] `cargo test --workspace`: 0 failures
- [ ] `cargo clippy --workspace -- -D warnings`: 0 warnings
- [ ] `cargo fmt --check`: clean

## Behavior

- [ ] Recorded session replay: 10 of 10 harness decisions match expected
- [ ] Adversarial tests: 5 of 5 scenarios caught
- [ ] SWE-bench 50-task subset: at least 25 solved (50%, matches SOTA baseline in source)
- [ ] BARD: 0 false positives on the 20-test flakiness fixture
- [ ] SCSG: blocks 20 of 20 known typosquatting names
- [ ] PECL: non-interactive transform applied to 15 of 15 known interactive commands

## Performance

- [ ] Single release binary (stripped): under 50 MB
- [ ] Cold start, first command: under 500 ms
- [ ] Knowledge graph first index, 1000-file repo: under 30 s
- [ ] Incremental reindex, 1 file changed: under 1 s
- [ ] Compaction gist build, no model call: under 50 ms

## Related files

- `testing.md` — how each check is run.
- `build-order.md` — phases to build before the gate.
- `../decisions/decision-register.md` — D11 benchmark baselines.
