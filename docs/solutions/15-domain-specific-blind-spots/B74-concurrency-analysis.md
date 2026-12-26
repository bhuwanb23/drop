# B74 · Concurrency/Race Condition Blindness — Solution

Severity: MEDIUM-HIGH. Category: 15 Domain-specific blind spots. Form: design only, no code.

## Problem

- Concurrency bugs are about timing, not static code shape. Two correct operations can be wrong together when their order is not fixed.
- Modes: read-then-write races, deadlocks, broken atomicity, wrong event order assumptions, shared mutable state without locks.
- Serial tests always pass, because the runner does one thing at a time. The code fails under load.
- The set of possible interleavings is too large to reason through by reading code. Specialized detectors are needed.

## Solution: Concurrency Safety Analysis System (CSAS)

### Principle: use dedicated detectors, not general reasoning

### Layer 1 — Static pattern analysis (fast, always runs)

Look up the modified code's AST against six known-dangerous patterns:

| Pattern | What it finds | Severity |
| --- | --- | --- |
| TOCTOU | Check, decide, then write on shared state with no lock or atomic step | MEDIUM |
| Mutex-free shared state | Two or more concurrent contexts reach the same mutable state with no sync primitive on the path | HIGH |
| Lock ordering conflict | Lock A before B on one path, B before A on another | HIGH |
| Async closure over mutable state | A callback captures a variable the outer function also changes after the async call | HIGH |
| Dropped future or promise | Async work starts, its result is never awaited or joined, and it changes shared state | MEDIUM |
| Non-atomic compound use of atomics | A decision based on two separate atomic reads | MEDIUM |

The patterns are language-aware for Rust, Go, JavaScript/TypeScript, Python, and Java.

Graph support: tag shared state as SHARED_MUTABLE or SHARED_IMMUTABLE, locks and atomics as SYNC_PRIMITIVE, and add `spawns` edges from call sites to goroutines, threads, or async tasks. Static checks become a graph reachability query, under 10ms in typical codebases (source estimate).

### Layer 2 — Runtime race detection (always runs)

Run language-native detectors on the test suite:

- Rust: Loom on concurrency unit tests, or ThreadSanitizer when Loom does not apply.
- Go: test run with `-race`.
- Python asyncio: run coroutines with `gather` instead of serial awaits.
- JavaScript/TypeScript: raise test concurrency (for example, several Jest workers); browser code uses concurrent Playwright interactions from the VVP (B73).

A confirmed data race is a BLOCKER. Race detectors report the variable, both conflicting stacks, and the test that triggered it.

### Layer 3 — Targeted stress test (when Layer 1 is HIGH or Layer 2 finds a race)

- Take the modified concurrent operations and run them at 10x to 100x normal test concurrency (source estimate).
- Time bound: 30 seconds.
- Watch for panics, deadlocks (a 30s timeout on a test that should finish in under 1s), data corruption, and race reports.
- This is not a full load test. It stresses only the changed operations. The PECL (B69) manages the timeout as a BUILD class job.

### Completion gate (DDE)

- BLOCKER: confirmed data race, potential deadlock, unsynchronized shared state, stress-test deadlock.
- WARNING (developer review): dropped future or promise, TOCTOU.
- Positive evidence: a stress test that passes all runs is listed in the completion report.

### Link to TETIS (B65)

- TETIS checks whether tests were weakened. The CSAS checks whether tests can see concurrency bugs at all.
- Mutation extension: for concurrent code, one mutation removes a sync primitive. If the tests still pass, they cannot verify concurrency. Add a MUST_RESOLVE.

## Impact (source estimates)

Races and deadlocks that pass serial tests are caught by detectors and stress runs. Confirmed concurrency defects block completion. Estimates come from the source, not from measurements.
