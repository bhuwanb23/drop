# B54 · Lazy Code Heuristics — Solution

Severity: HIGH. Category: 11 Business logic and domain. Form: design only, no code.

## Problem

- The agent understands the goal but takes a shortcut that only looks right.
- Canonical case: the task said filter vendors by regional address. The agent filtered by vendor name because it was easier and passed most tests.
- Constraint decay: performance drops 30+ points when explicit structural rules (architecture, database, ORM) pile up (source estimate).
- Logic errors are 71% of failures. Data-layer bugs are about 45% of logic failures (source estimates).
- Three types, three fixes:
  1. Lazy heuristic: right understanding, wrong implementation.
  2. Business-layer hallucination: right code, wrong world model. Example: the agent assumed damaged circuit boards need refrigeration; nothing in the spec said so.
  3. Constraint abandonment: rules dropped before reasoning starts. Example: user said keep the data layer architecture; the agent rewrote it anyway.

- Tests cannot catch this. Tests come from the same view as the code. If the plan missed a rule, the tests miss it too.

## Solution: Business Constraint Pre-Flight (BCPFS)

### Step 1: Constraint extraction (before ORIENT)

Run a mandatory pass on the task text before any exploration. Sort rules into four types:

| Type | Source | How |
| --- | --- | --- |
| Explicit | Task text | Pattern match on "must", "should not", "only when", "provided that", "restricted to", "required to". Record source location |
| Implicit | Project context | From graph: multi-tenant patterns -> tenant isolation; payments -> rounding and currency. Not invented by the model |
| Optimization | Task text | "Cheapest vendor", "shortest route", "highest margin" — not just valid, but best |
| Policy | Project memory and B29 constraint registry | Loaded automatically |

### Step 2: Constraint checklist (gate before coding)

- Turn the list into verifiable conditions, each with a check method:
  - explicit: inspect the matching logic in the code
  - implicit: graph query (is the filter or check present?)
  - optimization: run the described case
  - policy: B29 checker
- The model does not write the checklist freely. The harness builds it from the extracted list, so no rule can be skipped.

### Step 3: Lazy heuristic detector (after edit)

Code errors are loud; business errors are silent. So check on purpose.

For each rule, does the code implement it directly or use a proxy?
- direct: explicit logic for the rule
- proxy: a correlated signal that is not the rule

Common lazy shortcuts to flag:
- name match instead of attribute match
- hardcoded threshold instead of computed value
- first valid result instead of best valid result
- file extension instead of content type

If found: block "done". The agent must justify or fix the code.

### Data-layer check (for edits that touch queries)

- Does the query return all required rows (no extra filter)?
- Are all joins present (no N+1, no missing relation)?
- Tenant isolation when the project is multi-tenant?
- Does the ORM call match the installed ORM version (link B58)?

## Impact (source estimates)

Context-augmented code generation raises decision compliance by 49%. This design gives that context as a structured, checkable list, not free text. Targets the 30-point constraint decay.
