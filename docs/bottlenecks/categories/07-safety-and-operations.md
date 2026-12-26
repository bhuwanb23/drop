# Category 7: Safety and Operational Failures

The risk gap beyond code-level security.

## B37 · Destructive Operations Without Safeguards — CRITICAL

- Top 3 real-world agentic failures: constraint violations, destructive operations, authorization bypasses. They are most of operational safety, yet have near-zero academic coverage.
- SWE-bench mainly scores task resolution. It rarely checks constraint violations, repo corruption, secret leaks, or costly infra changes.
- Fix: classify each command before it runs:
  - safe: read-only
  - modifying: file edits, diff before apply
  - destructive: deletes, force-push, drop — need explicit approval

## B38 · Silent Failures — CRITICAL

- Silent failures (visible only through instrumentation) are the most underdetected risk in production.
- About 70% of silent failures were caught by humans seeing user-visible output.
- Longest-lived failures sit at seams between components.
- Fix: every action writes an observable trace. Log empty output. Flag a "pass" test with no assertions. Silent success is as risky as silent failure.

## B39 · Prompt Injection via Retrieved Content — HIGH (emerging)

- Top 2026 triage issues: cascading multi-step errors, indirect prompt injection via retrieved content, observability gaps.
- Also: supply-chain poisoning of coding-agent skill ecosystems.
- Fix: sanitize retrieved content before prompt use. Sandbox untrusted code. Treat issues, Stack Overflow, and docs as possible attacks.

## B40 · Security Debt in Generated Code — HIGH

- Trajectory-level security debt in coding agents.
- Example: agent adds a privacy bug (one user sees another user's data) because it missed multi-tenancy.
- Fix: run deterministic SAST on each generated block. Flag SQL injection, hardcoded secrets, missing auth checks, path traversal. No model call needed.
