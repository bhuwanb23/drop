# B59 · Developer Skill Degradation — Solution

Severity: MEDIUM (long-term). Category: 11 Business logic and domain. Form: design only, no code.

## Problem

- Research separates automation bias (accepting output without checking), complacency (less vigilance while watching), and skill decay (loss from disuse).
- Zhou et al. (2026): 15 bias types. 48.8% of programmer actions in LLM-assisted work are biased; developer-LLM interactions are 56.4% of biased actions (source estimates).
- Study: AI group scored 50% on a mastery quiz, hand-coding group 67%. Largest gap: debugging (source estimates).
- Cause: when the agent does the work, the developer builds no mental model. The debugging gap is worst because debugging is what you need when the agent is subtly wrong.

## Solution: Transparency-Preserving Protocol (TPCP)

The agent is not slower. It makes reasoning visible at key moments.

### Explain significant decisions (selective)

Not every choice. Only ones with a lesson:
- Choice between valid options: "Using BTreeMap not HashMap because test assertions rely on iteration order."
- Resolved ambiguity from domain reasoning: "Rounding down because tax should not overcharge; standard for retail."
- Non-obvious dependency: "Also updating api/handlers.rs because it passes validate_token's return straight to session_manager.create(). The new return type would mismatch."

These go in the completion report, not mid-run. No slowdown.

### Keep the verification chain visible

- Show tests and what the assertion proves: "This test sets the clock forward 2 hours, then checks the token is rejected and the error type is right."
- Show failing test diagnosis: "Fails because validate_token now returns Err(Expired) not Err(Invalid). Update the expected variant."

Rule: show results and the diagnostic reasoning. Debugging is the skill the AI group lost; visible diagnostic chains keep it.

### Skill-building flags (optional, per project)

Flag moments the developer may want to learn:
- "This is a borrow-checker constraint. Ask me if you want the reason."
- "This async pattern is non-obvious because..."

Off by default; experienced devs may find it patronizing.

## Impact (source estimates)

Understanding is preserved along with speed. Not measured.
