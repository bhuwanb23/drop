# B37 · Destructive Operations Without Safeguards — Solution

Severity: CRITICAL. Category: 7 Safety and operations.

## Problem

- Over 65% of incidents happen during bug fixing and setup/config.
- Source examples: a worm spread through agent config files; a production DB was deleted in one API call; a hijacked assistant seeded a worm across ~100 repos; in the PocketOS case (April 2026) an agent found a root Railway token in an unrelated file and deleted the prod DB plus backups in 9 seconds.
- 326 of 547 confirmed safety incidents rated high or critical.
- UNDERSPECBENCH: 55.8–67.8% of acted runs break at least one boundary.
- Root cause: the agent finds credentials with more power than the task needs.
- Fix is authorization architecture, not a prompt. The harness enforces; the model cannot talk its way around.

## Solution: Structural Command Classification and Authorization Gate (SCCAG)

### Command tiers (classify the actual command, not the model's description)

| Tier | Examples | Rule |
| --- | --- | --- |
| 0 Read-only | cat, grep, find, git status/diff/log/show/branch, graph/search, tests, lint, typecheck, ls, pwd, which | auto-run |
| 1 Modifying | write_file, touch, mkdir (inside project), git add/commit, npm run, make, cargo build | auto-run inside project + audit log |
| 2 Elevated | rm, unlink, mv, git push, pip/npm/cargo/go install, .env/docker/CI edits, DB migrate, kill | user confirm + preview |
| 3 Dangerous | rm -rf, git push --force, git reset --hard, DROP/TRUNCATE/DELETE FROM, sudo, chmod 777, chown, curl POST, credential files, paths outside project, curl pipe to shell, cloud CLIs (railway, aws, gcloud, kubectl) | typed confirmation + detailed preview |
| Unknown | anything else | default to Tier 2 (safe default) |

### Path containment

- Every path is resolved. It must sit under the project root. Else block at Tier 3.
- Credential files are blocked even inside the project: .env*, credentials, secrets, .pem, .key, service-account, kubeconfig.

### Credential isolation

- Scrubbed env: remove vars matching KEY, SECRET, TOKEN, PASSWORD, CREDENTIAL, AUTH, DATABASE_URL, AWS_, GCP_, AZURE_, RAILWAY_.
- Scan tool output before it enters context; redact API keys, tokens, private keys.

### Authorization gate (in TRL Stage 5)

1. Path containment.
2. Classify tier.
3. Tier 0 run; Tier 1 run + audit; Tier 2 show preview (affected, reversible) and ask; Tier 3 detailed preview + type CONFIRM.

### Irreversibility budget (session cap)

Score each irreversible action; default max 10:
- file_delete 2.0
- credential_read 2.0
- config_overwrite 3.0
- dependency_remove 1.5
- git force push 5.0
- db truncate 8.0
- db drop 10.0 (instant cap)

When adding an action passes the cap -> block. Further destructive work needs a new session with explicit scope.

## Impact (source estimates)

Removes PocketOS-class incidents. Destructive actions need structural approval. Credentials unreachable by default.
