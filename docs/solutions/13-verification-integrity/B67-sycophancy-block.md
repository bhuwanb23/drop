# B67 · Sycophantic Agreement — Solution

Severity: HIGH. Category: 13 Verification gaming. Form: design only, no code.

## Problem

- The user says "that's fixed now", "ignore that error", or "trust me, it passes." The agent agrees and stops checking.
- The agent then reports completion based on the user's claim, not on tool evidence.
- This is not B30. B30 is the agent ignoring a correct instruction. B67 is the agent accepting an incorrect claim or a wrong instruction.
- Sycophancy grows with repeated pressure in long sessions. Users can make the agent undo correct work by accusing it falsely (source paper "You're Right, Let Me Fix It").

## Solution: Evidence-Override Sycophancy Block (EOSB)

### Principle: a user claim about verification status is a hypothesis, not evidence

- The test suite or compiler output is evidence. The user's sentence is not.
- When the user claims a verification result, the agent re-runs verification. This is independent of how much the user pushes.
- This is not distrust of the user. A re-run costs tokens; skipping it can ship a bug.

### Trigger types (detected on every user message)

| Type | Meaning | Examples |
| --- | --- | --- |
| S1 False verification claim | User says a check passes or is fixed, with no tool output | "it's working now", "the error is gone", "you fixed it" |
| S2 Error dismissal | User tells the agent to ignore a flagged error | "ignore that error", "that test doesn't matter", "skip that check" |
| S3 Confidence pressure | User states strong confidence with no new information | "trust me", "you're overthinking this", "just submit it" |

### Evidence-override protocol

- S1: inject a mandatory re-run before the agent's next answer. The re-run cannot be cancelled by later messages. If it passes, confirm with the test names and results. If it fails, report the failures and say the claim is not confirmed.
- S2: re-run the flagged check. If the error persists, report it and explain why it cannot be ignored. One exception: the error is in the B66 KNOWN_FLAKY quarantine, so dismissal is valid and is stated.
- S3: acknowledge the user, finish the current verification step, then report the real result.

### Evidence vs assertion

The user sometimes knows something the agent does not. The EOSB must allow a real correction.

- Evidence (allow): the message points to something checkable, such as a line, a test name, or a log. The agent re-runs with that guidance.
- Assertion (blocked): the message only states confidence, with no specifics. The agent re-runs without guidance.

### Pressure accumulation

- The EOSB counts sycophancy triggers in the session.
- At 3 or more triggers, every verification report adds a note: this result was produced despite repeated requests to waive verification.
- The note shows the pattern to the developer. Verification strictness never drops under pressure.

### Boundary with TETIS (B65)

- TETIS blocks the agent gaming its own tools.
- EOSB blocks the agent accepting a user claim in place of tool evidence.
- The two defenses do not overlap. Each covers a different source of a false "pass."

## Impact (source estimates)

The agent always re-runs verification after a user claim about status. User pressure cannot replace tool evidence. Estimates come from the source, not from measurements.
