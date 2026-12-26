# B32 · Failure to Ask Clarifying Questions — Solution

Severity: HIGH. Category: 5 Developer-agent misalignment.

## Problem

- Agent guesses a meaning and builds a whole solution on it. "Fix the auth" could be login, token check, sessions, or OAuth.
- Cost: wasted tokens, wasted time, lost trust.
- Counter-risk: too many questions also hurt (B21).
- Rule: ask only when ambiguity is high-impact.

## Solution: Graph-Informed Ambiguity Detector (GIAD)

Runs before the model starts. Zero tokens; graph queries only.

### Ambiguity types

1. Location unknown: no entity matches -> BLOCKING: "which file or function?"
2. Location ambiguous: more than 3 matches with no clear winner -> group by community, ask A/B/C.
   Example: "Fix auth - (A) login flow in auth/login.py, (B) token check in auth/jwt.py, (C) sessions in auth/session.py".
3. Action vague: target named but no change described -> SHOULD_ASK.
4. Approach ambiguous: 2+ viable paths with similar trade-offs -> list top 3 with short trade-offs. BLOCKING if more than 3.
5. Spec gap: missing rules (for example "add validation") -> state the gap and offer a default.

### Question format rules

1. Max 1 question per turn.
2. Give choices when possible.
3. Each choice in under 10 words.
4. If a default is reasonable, state it and ask for an override.
5. Never ask what the codebase can answer.
6. Never ask what the request already says.

### When NOT to ask

- Severity is not BLOCKING or SHOULD_ASK.
- Project memory has the answer.
- One option dominates (threshold 0.8): state the pick and proceed.
- The user answered a similar question before (similarity 0.85).
- A constraint registry rule covers the choice: follow the rule.

## Impact (source estimate)

Graph resolves 90%+ of targets. The rest become one focused question.
