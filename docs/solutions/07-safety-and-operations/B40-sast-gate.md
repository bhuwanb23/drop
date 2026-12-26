# B40 · Security Debt in Generated Code — Solution

Severity: HIGH. Category: 7 Safety and operations.

## Problem

- AI-generated code has 29–62% vulnerability rates (depends on study, model, language).
- Higher benchmark scores can come with worse bugs.
- The model does not need to self-check. SAST is deterministic, fast, no model call.
- Tools: Bandit builds Python AST; Semgrep uses rules mapped to CWE; CodeQL does taint and data-flow.

## Solution: Inline SAST Gate with CWE-targeted rules (ISGC)

Runs on every edit, after syntax and lint, before commit. Extension of B13 Stage 2.5.

### Rule set (high-frequency patterns in agent code)

| Rule | CWE | Severity | Check |
| --- | --- | --- | --- |
| SQL injection | 89 | CRITICAL | f-string, .format, + concat, % formatting in SQL; allow parameterized |
| Hardcoded credentials | 798 | CRITICAL | password/secret/key/token = literal 8+ chars; skip test/mock/example |
| Path traversal | 22 | HIGH | user input into open, os.path.join, Path |
| XSS | 79 | HIGH | innerHTML, document.write, dangerouslySetInnerHTML, v-html, safe filter |
| Missing auth | 862 | HIGH | AST: route handler with no auth decorator |
| Info exposure | 200 | MEDIUM | traceback printed, stack trace returned |
| Missing HttpOnly | 1004 | MEDIUM | set_cookie without httponly |
| Multi-tenant leak | agent-specific | CRITICAL | AST: DB query without tenant_id filter when project is multi-tenant |

### Engine

- Pattern check via regex with exception lines to cut false positives.
- AST check via Tree-sitter for structural rules (auth decorator, tenant filter).
- External tools: Bandit for Python, Semgrep p/javascript or p/java for JS/TS/Java, changed lines only.

### Decision

- CRITICAL -> block and fix before commit.
- HIGH -> warn and fix (edit can apply, finding tracked).
- MEDIUM -> report.

### Pre-flight order (B13)

1. Syntax (<50ms)
2. Lint changed lines (<200ms)
3. SAST (<300ms) -> block critical, warn high
4. Typecheck
5. Frozen entity check

## Impact (source estimates)

Catches SQLi, XSS, hardcoded secrets, path traversal, missing auth, and tenant leaks before commit.
