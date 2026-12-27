# Phase 6 — Safety Enforcement Layer (SEL)

Goal: dangerous operations need approval. Prompt injection cannot hijack the agent. SAST runs on every edit. All actions are observable.

| Sub-phase | What gets built |
| --- | --- |
| 6.1 | SCCAG (command safety classifier): Tier 0/1/2/3 class for all shell commands. Static check at TRL Stage 2. |
| 6.2 | OATSV (observable action trace and silent failure detector): evidence hash on every tool result, detect silent failures |
| 6.3 | DDCIP (prompt injection defense): trust tiers SYSTEM > USER > PROJECT > EXTERNAL > UNTRUSTED. Limits after untrusted content. |
| 6.4 | ISGC (inline SAST scanner): detect CWE-89, CWE-798, CWE-22, CWE-79, CWE-862, CWE-200 as EIL pre-flight Stage 2.5 |
| 6.5 | Path containment: all file operations stay inside the project root. Path traversal blocked. |
| 6.6 | Credential scrub: filter env vars before subprocesses, hide secrets in action trace output |

## Phase 6 gate

- SQL injection in generated code is flagged.
- Force-push to main is blocked.
- Reading an external URL (untrusted) limits later tool access.
- All tool calls are logged with evidence hashes.

## Related files

- `../README.md` — plan overview.
- `../../spec/credentials.md` — env filter rules.
- `../../architecture/breakdown/layers/06-safety-enforcement.md` — SEL design.
