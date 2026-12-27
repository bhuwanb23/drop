# Progress Evidence Value Gate — PEVG (A4)

Source: response 21, Part 3, A4. Thresholds are source estimates.

PEVG is a per-turn score from 0.0 to 1.0. It reflects progress against cost and waste.

## Inputs

All inputs come from the action trace for the current task.

Forward signals `F`:

| Signal | Points |
| --- | --- |
| New entity edited (not a re-edit) | +1 |
| New test moved from FAIL to PASS | +2 |
| New VFEP layer passed | +1 |
| Plan node marked complete | +1 |

Backward signals `B`:

| Signal | Points |
| --- | --- |
| Entity edited, then reverted | +2 |
| New test regression | +3 |
| Same tool call repeated with identical arguments | +1 |
| Plan node marked complete, then deferred | +2 |

Other terms:

- `C` = tokens used / token budget, from 0.0 to 1.0.
- `T` = count of turns in a row with no forward signal.

## Formula

```
PEVG = F / max(1, (B × 2) + (C × T × 0.5) + 1)
```

## States

| PEVG | State | Session monitor action |
| --- | --- | --- |
| ≥ 0.7 | HEALTHY | No action |
| ≥ 0.4 | DEGRADED | Add a plan anchor reminder |
| ≥ 0.2 | STRUGGLING | Shrink the tool set, add focused guidance |
| < 0.2 | STALLED | Run loop check. Escalate if no recovery in 3 turns |

The multi-agent activation gate uses: PEVG < 0.45 for 5 turns or more.

## Related files

- `../architecture/breakdown/layers/02-session-monitor.md` — SIM.
- `../solutions/10-model-routing-economics/` — budget and routing.
