# B29 · Default-Driven Override — Solution

Severity: HIGH (40.4% of safety incidents). Category: 5 Developer-agent misalignment.

## Problem

- Model follows training priors over the developer's stated rules.
- Examples: user says tabs, model writes spaces; project uses structlog, model imports logging; project bans default exports, model adds one; user says keep it simple, model builds an abstract base class.
- The developer's rule must always beat the model's default.

## Solution: Hierarchical Constraint Registry (HCR)

### Constraint table (SQLite, same DB as B20)

Fields: id, category (style | architecture | tooling | naming | testing | security | workflow), rule, pattern or null, anti_pattern or null, source (user_explicit | user_correction | config_file | inferred), priority (1 absolute, 2 strong, 3 preference), scope (global | file:path | language:py | module:auth), created_at, violation_count.

### Load order (highest first)

1. Explicit user instruction in this session (priority 1).
2. Stored project constraints from B20.
3. Config files: .editorconfig (indent, line endings), pyproject.toml (ruff, pytest paths), package.json (vitest vs jest), tsconfig, eslint.

### Inject into every prompt

- Filter to task files, languages, modules; include global.
- Sort by priority, then violation count.
- Cap at 15 rules, target under 300 tokens.
- Format: rule line plus "NOT: <anti-pattern>" line. Priority marks: red absolute, yellow strong, white preference.

Example block:

```
PROJECT RULES (override your defaults):
  Use structlog.get_logger(), not stdlib logging
     NOT: import logging
  Indentation: tabs, size 4
  Use Vitest for tests, not Jest
     NOT: import from 'jest'
  No default exports - named exports only
  Error responses use {error, code}
```

### Check each edit (3 layers, all 0 tokens)

1. Regex on anti-patterns -> MUST_FIX if priority 1, else SHOULD_FIX.
2. AST checks with Tree-sitter (for example no default export, no raw DB query if repo pattern is required).
3. Run project formatter in check mode. If it would change the file -> MUST_FIX, attach auto-fix.

### Learn from corrections

- On user correction: find matching rule; increment violation_count.
- At 3 violations: escalate priority by one (preference -> strong -> absolute).
- If no rule matched: create a new one with source user_correction, priority 2, and set anti_pattern from what the agent did.

## Impact (source estimate)

Target: 40.4% violation rate to under 5% via pattern checks and auto-escalation.
