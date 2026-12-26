# Shared Control Plane for B09–B15

One **Session Intelligence Monitor (SIM)** runs beside the agent loop. It gives the agent a "mirror": a live model of its own run state.

## Checks each turn, before the agent acts

| # | Check | Bottleneck | Action |
| --- | --- | --- | --- |
| 1 | Checkpoint check: is a correct solution frozen? | B09 | Inject freeze notice if tests pass |
| 2 | Attribution check: source of last failure? | B09 Expanded | Spec / capability / context / environment |
| 3 | Plan anchor: still on the plan? | B10 | Re-inject plan anchor if drifted |
| 4 | Location check: does it know where the code is? | B11 | Navigation Trap -> force graph lookup |
| 5 | Loop check: repeating itself? | B12 | Exact / semantic / oscillation |
| 6 | Pre-flight check: edit valid? | B13 | Syntax / lint / type / frozen entity |
| 7 | Completion check: tests pass? stop? | B14, B04 | Graduated verification, hard stop |
| 8 | Coverage check: impact map gaps? | B15 | Block done if MUST EDIT items remain |

Timing: checks 1–6 inline, target <100ms per turn. Check 7 runs async (test run, 5–30s).

## Combined impact estimate (source values)

| Bottleneck | Mechanism | Estimated impact |
| --- | --- | --- |
| B09 | Freeze-on-pass checkpoints | Recovers 100% of near-correct-corrupted cases |
| B09 Expanded | Failure attribution | Removes 41.8% wrong-layer retries |
| B10 | Plan anchor + codebase validation | Stops wrong-file edits before they start |
| B11 | Graph-first symbol resolution | Removes Navigation Trap loop |
| B12 | Multi-layer detection + escalation | Cuts loop steps from 35–60% to <5% |
| B13 | Pre-flight gate | Prevents 51.7% cascade rate |
| B14 | Graduated protocol + hard stop | Removes post-solution polishing |
| B15 | Impact map + checklist | Closes 11–15% file coverage gap |

Categories 1 + 2 together target 8–12x useful work per token and fewer task failures. These are estimates from the source, not measured results.
