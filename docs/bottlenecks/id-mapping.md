# Bottleneck ID Mapping (v1 to v2)

Problem: the v1 register (`bottleneck-register.md`, B01–B20) and the v2 map (`complete-bottleneck-map.md`, B01–B27) reuse the same IDs for different items. Do not mix them.

Treat v2 as the current map. Use v1 only as history.

## Same or close meaning

| v1 | Meaning | v2 |
| --- | --- | --- |
| B02 | Repeated repository reading | B01 (over-read) + B02 (re-read) |
| B07 | Unproductive agent loops | B12 (infinite loops) |
| B11 | Weak persistent memory | B20 (session memory loss) |
| B13 | Verification overhead | B14 (excessive verification) |
| B19 | Tool-output inefficiency | B03 (grep-and-read explosion) |
| B09 | Multi-agent overhead | B26 (coordination loss) |

## Different meaning, same ID (collisions)

| ID | v1 meaning | v2 meaning |
| --- | --- | --- |
| B01 | Context pollution | Massive file over-reading |
| B03 | Inefficient tool execution | Grep-and-read explosion |
| B04 | Excessive reasoning | Termination lag |
| B05 | Poor codebase understanding | Prompt-induced waste |
| B06 | Context compression errors | Harness-level token waste |
| B07 | Unproductive agent loops | Context accumulation bloat |
| B08 | Weak failure recovery | Language-dependent token inflation |
| B10 | Inefficient code editing | Strategic misalignment |
| B12 | Unnecessary model calls | Infinite loops |
| B14 | Stale repository intelligence | Excessive post-solution verification |
| B15 | Cache inefficiency | Incomplete multi-file understanding |
| B18 | Unreliable experience learning | Additive-only coding |
| B19 | Tool-output inefficiency | Small changes breaking everything |
| B20 | Missing observability | Session memory loss |

## v1 topics with no direct v2 ID

- B12 Unnecessary model calls → closest v2: B06 (harness), B08 (language)
- B14 Stale repository intelligence → not in v2
- B15 Cache inefficiency → part of v2 B06
- B16 Inference bottlenecks → not in v2
- B17 Poor task decomposition → closest v2: B22 (complexity ceiling)
- B18 Unreliable experience learning → closest v2: B20 (memory)
- B20 Missing observability → not in v2

## Decision needed

Pick one ID scheme before writing more findings. Options:

1. Adopt v2 only. Move the v1-only topics into v2 as B28+.
2. Keep separate prefixes: v1 = B01–B20, v2 = C01–C27.
3. Merge into one list with unique IDs.

Status: Open.
