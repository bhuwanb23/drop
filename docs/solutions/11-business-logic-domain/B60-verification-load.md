# B60 · Verification Fatigue (Human Side) — Solution

Severity: HIGH. Category: 11 Business logic and domain. Form: design only, no code.

## Problem

- CHI 2026: AI coding help cuts task time by 22%. The same paper finds "verification load" predicts fatigue across later sessions. Dashboards show the first number, not the second (source estimates).
- 2026 numbers: review time up 441.5%, 96% do not trust AI code, 48% check it (source estimates).
- Senior engineers absorb most of it; they can see subtle errors.
- "Agentic fatigue": exhaustion from watching several agents at once. HBR's "AI brain fry": heavy oversight costs more mental effort and causes overload.
- The root: if code may have logic bugs (B54), broken dependencies (B55), fake APIs (B58), or extra design (B57), the developer must read every line. "Might be subtly wrong until prod" is heavy.
- The fix is not "trust more". It is giving structured, automated evidence so attention goes to judgment, not basic checks.

## Solution: Verification Load Reduction (VLRA)

Goal: lower verification load so developer effort goes to judgment calls.

### 1. Completion evidence package (auto-generated, scannable)

Built from data, not written by the model:
- Header: task done, N files changed, M tests passing, 0 SAST issues.
- Changes: file, entity modified, lines, what was added (from the diff).
- Evidence (from B48): targeted tests, full suite, lint, SAST.
- Business constraints (B54): each with pass mark and line.
- Uncovered items: gaps, marked new or existing.
- Human review needed (B48 Layer 4): risk path and why.

Target: scan in 30 seconds and decide "merge" or "look at this one thing".

### 2. Diff minimization and annotation

- Minimal: only changed lines, not large context blocks.
- Annotated: each hunk has a reason ("return type changed to Result to allow error pass-through").
- Risk marks: security, complex logic, interface changes are highlighted.

### 3. Verification load tracking (B24 dashboard)

Show beside token cost:
- Automation coverage: percent of correctness checked automatically.
- Human review scope: N lines, M concern areas.
- Time estimate: "usually X minutes for this size and risk".

### 4. Protect senior attention

Bring seniors only what needs them:
- Yes: interface changes with broad fanout, security paths, business logic with flagged uncertainty, cross-module changes.
- No: single-entity bug fixes with all tests passing and clean SAST, test additions for existing behavior, docs, style.

Needs tooling that produces evidence and a team that accepts evidence-backed low-risk approvals.

## Impact (source estimates)

Review effort becomes proportional to risk. Not measured.
