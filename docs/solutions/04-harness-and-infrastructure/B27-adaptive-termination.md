# B27 · Early Stopping Is Harder Than It Looks — Solution

Severity: MEDIUM. Category: 4 Harness and infrastructure.

## Problem

- At the 75k token cap, uninterrupted continuation has higher solve rates at lower mean token cost than restart policies. "Detect failure, restart" burns budget and loses context.
- Unlimited continuation is also bad: 35–60% of run time is spent after the solution is already correct.
- 1–8% of runs undo their own correct patch.

## Solution: Continuation-Biased Adaptive Termination (CBAT)

Default to continue. Never restart on predicted failure. Stop only on positive evidence, or escalate at budget end.

### Never

- Restart on predicted failure
- Stop because token count is high
- Stop because turn count is high
- Restart with a different prompt

### Always

- Continue while progress happens
- Stop only with test evidence (B04 PEVG)
- Checkpoint before risky turns (B09)
- Protect frozen solutions (B09)

### Progress signals

Positive (reset stall counter): new entity read, plan step done, more tests pass, error fixed, new file edited, fewer lint warnings.

Stall (raise stall counter): re-reading a cached file, third edit to the same entity, test result unchanged, loop detected (B12), scope violation (B19).

### Decision tree

1. PEVG confidence >= 0.85 and tests pass -> STOP_VERIFIED.
2. Full suite passed, no edits after -> FORCE_STOP.
3. Stall counter >= 5 -> ESCALATE with checkpoint, tried approaches, stall reason.
4. Phase turn budget hit -> ESCALATE with partial diff and remaining steps; or ask to continue/stop.
5. Session token budget hit -> BUDGET_STOP: extend, save and stop, or switch to cheaper model.
6. Else -> CONTINUE.

### Anti-self-destruction

- After a frozen checkpoint, inject a strong stop notice.
- If the agent tries to edit a frozen file: run tests first. Still pass -> block the edit. New failure -> allow with checkpoint.
- No change for 2 turns after verification -> force stop.

### Spatial disorientation (the one rollback case)

- If stalled 3+ turns, check whether recent files overlap the plan's target community (<0.2).
- If lost: roll back to the last checkpoint with overlap >0.5; do not restart from zero.
- If none exists: escalate and ask which module is right.
- If in the right area but stuck: continue with a new-approach hint.

This is a reset to a known-good position, not a failure restart.

## Integration

- B04 PEVG for positive stop.
- B09 freeze protocol.
- B12 loop detector for stalls.
- B01 community overlap for disorientation.
- B21 compact escalation format.
- B24 budget dashboard.

## Impact (source estimates)

Avoids the restart trap. Protects correct patches. Recovers from wrong-area drift. Cuts termination lag to <5%.
