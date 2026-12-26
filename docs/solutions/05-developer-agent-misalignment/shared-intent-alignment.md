# Shared Intent Alignment Layer (IAL) for B28–B32

One layer, four checkpoints per turn.

## Pre-task (before ORIENT)

1. Intent extraction (B28): parse what was asked.
2. Ambiguity detection (B32): ask one focused question if needed.
3. Constraint loading (B29): session rules, stored rules, config files.
4. Instruction anchoring (B30): pull out HOW constraints.
5. Scope boundary (B28): allowed entities.
6. Definition-of-Done (B31): build completion criteria.

Output: an IntentPackage with request boundary, constraint block, instruction anchor, done criteria, resolved ambiguities.

## Per-action (in SIM pipeline after each edit)

7. Scope check (B28).
8. Constraint check (B29).
9. Instruction check (B30).

Any violation -> block or must-fix before more work.

## Pre-completion (before any "done")

10. Done criteria check (B31).
11. PR size check (B28).
12. Constraint violation summary (B29).
13. Instruction checklist (B30).

Any fail -> the agent cannot claim done.

## Post-session

14. Save new constraints from corrections (B29).
15. Update violation counts (B29).
16. Save resolved ambiguities to project memory (B32).

## Cross-category links

- With Category 2: B28 = B19 with a request trigger; B31 gives the stop signal for B14; B32 stops bad plans before B10.
- With Category 3: B29 is structured project memory (B20); B30 catches "almost right" (B16) at the source; B32 protects developer attention (B21).
- With Category 4: IAL runs inside B25. Pre-task before ORIENT, per-action in SIM, pre-completion before VERIFY emits evidence.

## Impact (source estimates)

| Bottleneck | Metric | Target |
| --- | --- | --- |
| B28 | Scope creep | Blocked at harness level |
| B29 | Constraint violations | 40.4% -> <5% |
| B30 | Instruction failures | 91.49% -> <15% |
| B31 | False done claims | Structurally impossible |
| B32 | Wrong target chosen | 90%+ auto-resolved; rest one question |

Source says this is the highest-impact category for production trust. Numbers are source estimates.
