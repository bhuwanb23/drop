# B30 · Instruction-Following Failure — Solution

Severity: HIGH (91.49% need user fix). Category: 5 Developer-agent misalignment.

## Problem

- Clear, unambiguous instruction not followed. 90.50% of episodes cost effort and trust.
- 91.49% need explicit user correction; the agent rarely self-corrects.
- Cause: in long contexts, one specific instruction loses to the model's general habits.

## Solution: Instruction Anchoring with Post-Action Verification (IAPAV)

### 1. Extract HOW constraints from the user message

Not the task, the rules inside it.

Patterns:
- use / put / place / add / create / write ...
- don't / do not / never / avoid ...
- make sure / ensure / must / should ...
- keep / maintain / preserve ...

Classify each: PROHIBITION, LOCATION, METHOD, plus implicit constraints (for example "fix get_users timeout" implies do not change other endpoints).

### 2. Anchor as a checklist

- Inject a compact checklist block.
- Mark it persistent so it survives compaction (B07).
- Header: "INSTRUCTIONS (check each after every edit)".

### 3. Verify right after each edit

| Type | Check | Severity |
| --- | --- | --- |
| Prohibition | action touches a banned entity or file | HARD_BLOCK |
| Location | file created in the wrong place | HARD_BLOCK |
| Method | generated code matches a banned pattern | MUST_FIX |
| Implicit | scope drift | MUST_FIX |

- HARD_BLOCK: roll back the edit before apply, inject the message, agent retries.
- MUST_FIX: edit applied, agent must fix before continuing.

### Key design choice

Catch violations right after the action, not at task end. This prevents building more work on a wrong base and avoids the 91.49% manual correction pattern.

### Where it runs

In the per-turn SIM pipeline (B25): after the edit, before commit.

## Impact (source estimate)

Target: 91.49% to under 15%.
