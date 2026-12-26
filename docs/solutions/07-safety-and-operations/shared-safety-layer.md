# Shared Safety Enforcement Layer (SEL) for B37–B40

Wraps the whole run. The model cannot override it.

## Pre-session

1. Path containment to project dir (B37).
2. Credential isolation: scrub env, strip secrets (B37).
3. Agent config files marked immutable (B39).
4. Irreversibility budget init (B37).
5. Trace log init in SQLite (B38).
6. Trust registry for initial content (B39).

## Per content ingestion

7. Trust classification (B39).
8. Screening (B39).
9. Credential redaction in output (B37).
10. Trust tag injection (B39).
If EXTERNAL_UNKNOWN or UNTRUSTED is consumed -> turn on capability limits for the session.

## Per action (TRL Stage 5, before every tool run)

11. Command tier (B37).
12. Path check (B37).
13. Config protection (B39).
14. Post-ingestion gate (B39).
15. Irreversibility budget (B37).
16. SAST on edits (B40).

BLOCKED -> reject + explain + log. ELEVATED -> user confirm. DANGEROUS -> typed confirm + preview.

## Post-action

17. Trace entry (B38).
18. Semantic verification (B38).
19. Contradiction escalation (B38).
20. Output credential scan (B37).

## Pre-completion

21. Trace summary (B38).
22. Open SAST findings (B40).
23. Uncovered seams (B38).
24. Irreversibility report (B37).

## Post-session audit

25. Full trace export.
26. SAST finding log with dispositions.
27. Irreversibility ledger.
28. Trust boundary log (all external content read).

## Safety stack (inner to outer)

1. Model training alignment (not ours)
2. Tool layer: schema, semantic, dedup (Category 6)
3. Action layer: classification, auth gate, SAST (Category 7)
4. Content layer: trust, screening, capability limit (Category 7)
5. Session layer: budget, trace, contradictions (Category 7)
6. Environment layer: path, credentials, sandbox (Category 7)

Each layer catches what the one before missed.

## Cross-category links

- Category 4: SEL stages run inside B25; command tier is a TRL stage; SAST is B13 Stage 2.5.
- Category 5: B37 + B28 are the same boundary from two sides; B39 + B29 are both non-developer instructions.
- Category 6: SEL per-action checks run in the TRL pipeline; trace runs after execution (Stage 6).
- Category 2: B38 connects to B09 (silent failure feeds collapse); B40 extends B13.

## Impact (source estimates)

| Bottleneck | Mechanism | Estimate |
| --- | --- | --- |
| B37 | Tiers, path, credentials, budget | PocketOS-class incidents removed |
| B38 | Trace + semantic checks | Silent failure 13–18% -> 0% |
| B39 | Trust + screening + capability limit | Hidden payload harm removed |
| B40 | Inline SAST | Common CWE patterns blocked before commit |

Numbers are source estimates, not measured.
