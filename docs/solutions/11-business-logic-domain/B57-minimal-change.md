# B57 · Over-Engineering Simple Changes — Solution

Severity: MEDIUM-HIGH. Category: 11 Business logic and domain. Form: design only, no code.

## Problem

- The agent does more than asked: extra abstractions, patterns, general solutions for one specific problem.
- Real case: user said "do NOT change existing code, only ADD new code" to patch a Cloudflare Workers deploy. The agent changed existing code.
- Fowler's catalog lists over-engineering and unnecessary features as a top-three recurring failure.
- Same root as B28: training rewards thorough, impressive code. A strategy pattern looks better than a simple `if`.

## Solution: Minimal-Change Scope Enforcer (MCSE)

Works with RBAA (B28) and the simplicity rules (B19). New part: a complexity ceiling check on the plan before execution.

### Plan complexity assessment (before PLAN is final)

- Change Ratio = planned lines changed / estimated minimum lines needed. For a "fix" or "simple change" task, ratio > 2.0 -> flag for review.
- Abstraction introductions: new interface, abstract base, pattern, or layer not requested. Each must be justified by the task. "This is better engineering" is not a reason; it is a scope violation.

### Plan anti-pattern scan (before any code)

Block unless in scope:
- "Refactor X while making the change"
- "Extract Y into a separate module"
- "Add Z for future extensibility" (YAGNI)
- New abstraction for a function called once
- Config for a hardcoded value that never changes

Rule: the smallest change that meets the task is the correct change. A 3-line fix beats a 50-line refactor with the same result.

### Simplicity default (enforced, not a preference)

Order approaches:
1. Change an existing entity as little as possible.
2. Add a small piece to an existing entity.
3. Create a new entity only if no existing one can extend.
4. Refactor only if the task asks.

Plans that break this order are flagged and must give a reason.

## Impact (source estimates)

Over-engineering is caught at plan level, before code exists.
