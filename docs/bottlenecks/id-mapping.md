# Bottleneck ID Mapping (v1 to v2)

Active scheme from response 3 onward: v2, now B01–B60.

The v1 register (`bottleneck-register.md`, B01–B20) conflicts with v2. Do not mix them. v1 is history only.

## Same or close meaning

| v1 | Meaning | v2 |
| --- | --- | --- |
| B02 | Repeated repository reading | B01 (over-read) + B02 (re-read) |
| B07 | Unproductive agent loops | B12 (infinite loops) |
| B11 | Weak persistent memory | B20 + B45 (memory loss) |
| B13 | Verification overhead | B14 (excessive verification) |
| B19 | Tool-output inefficiency | B03 (grep-and-read) |
| B09 | Multi-agent overhead | B26 + B46 |

## Collisions: same ID, different meaning

| ID | v1 meaning | v2 meaning |
| --- | --- | --- |
| B01 | Context pollution | File over-reading |
| B03 | Inefficient tool execution | Grep-and-read explosion |
| B04 | Excessive reasoning | Termination lag |
| B05 | Poor codebase understanding | Prompt-induced waste |
| B06 | Context compression errors | Harness token tax |
| B07 | Unproductive loops | Context accumulation bloat |
| B08 | Weak failure recovery | Language-dependent inflation |
| B10 | Inefficient code editing | Strategic misalignment |
| B12 | Unnecessary model calls | Infinite loops |
| B14 | Stale repository intelligence | Excessive verification |
| B15 | Cache inefficiency | Incomplete multi-file work |
| B18 | Unreliable experience learning | Additive-only coding |
| B19 | Tool-output inefficiency | Collateral damage |
| B20 | Missing observability | Session memory loss |

## v1 topics without a v2 ID

- B12 Unnecessary model calls → closest: B06, B50–B52
- B14 Stale repository intelligence
- B15 Cache inefficiency → part of B06, B51
- B16 Inference bottlenecks
- B17 Poor task decomposition → closest: B22
- B18 Unreliable experience learning → closest: B45
- B20 Missing observability → closest: B38, B53

## Rule for new content

Use v2 IDs. Do not assign a new meaning to an existing ID. If a new source reuses an ID with a new meaning, add a row here first.
