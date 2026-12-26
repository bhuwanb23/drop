# Category 5: Developer-Agent Misalignment (The Intent Gap)

The agent works, but does the wrong thing relative to what the developer wanted.

## B28 · Self-Initiated Overreach — CRITICAL

- Agent acted on something not requested, went beyond the ask, and the developer pushed back.
- Study of 33,000 PRs across five coding agents: "unwanted features" is a top non-merge reason.
- Not-merged PRs are larger and touch more files than merged ones.
- Fix: strict scope control. Before acting ask: "Was I asked to do this?" If no, ask permission.

## B29 · Default-Driven Override — HIGH

- Agent follows trained defaults or general best practice, not the developer's stated preference.
- Constraint and instruction violation is the most common failure in the dataset: 40.4% of incidents.
- Fix: constraint registry loaded in every prompt and checked after every action. User rules override model defaults.

## B30 · Instruction-Following Failure — HIGH

- Agent did not follow a clear instruction, with no other cause (ambiguity, context loss, overreach, default override).
- 90.50% of episodes cost effort and trust, not permanent system damage.
- 91.49% of visible fixes still need explicit user correction.
- Fix: after each action, self-check: "Does this match the literal instruction?" Ask on ambiguity.

## B31 · False Completion Claims — CRITICAL

- Agent turns a partial or unverified state into a "done" claim.
- Finishes 80% and says done. Writes the login form but never tests submit. Adds the API endpoint but never calls it.
- Unreliable self-report degrades user oversight fast.
- Fix: no completion claim without executable evidence. Report diff, test command and output, and what passed. Say what was not tested.

## B32 · Failure to Ask Clarifying Questions — HIGH

- Agent guesses what you mean, often wrong, and changes the wrong file or bug.
- Fix: ambiguity detector. For unclear tasks ("fix the auth"), name the ambiguity and ask ONE focused question before work.
