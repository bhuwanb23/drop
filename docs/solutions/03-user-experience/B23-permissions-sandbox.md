# B23 · Security and Dangerous Actions — Solution

Severity: HIGH. Category: 3 User experience.

## Problem

- 2025 risk: bad code (SQL concatenation, hardcoded keys).
- 2026 risk: agent runs with real credentials. It executes destructive operations with production access.

## Solution: Tiered permission system with destructive action preview

### Tiers

| Tier | Examples | Rule |
| --- | --- | --- |
| 0 Safe | read_file, search, graph_query, lint, typecheck, run_tests, git status/diff, ls, cat, grep | always allowed |
| 1 Standard | write_file (project only), git_commit (checkpoint branch), create_file, dev dependency install | allowed, audited; write must pass B13 |
| 2 Elevated | delete_file, prod dependency install, git_push, db migration, config/env/CI/Dockerfile/gitignore edits | user approval + reversibility + preview |
| 3 Dangerous | rm -rf, drop_table, truncate, chmod, external curl/wget, arbitrary exec, credential edits, force push | double confirm, show simulated effect, type CONFIRM <id> |

Constraints: commits go to a checkpoint branch, never main/master. Prod dependency installs flag lockfile changes.

### Command sanitization

- Parse shell with a bash parser. Classify each pipeline command.
- Force approval for: glob deletes, pipes into DBs, network calls, permission changes, anything tier >=2.

### Sandbox defaults

- Writable: project root only.
- Readable: project root + system dirs like /usr; block /, home, .ssh, .aws, prod env files.
- Network: localhost only; block external by default.
- Processes: max 10 at once, 5 min max run, block sudo, su, ssh, scp.

## Integration

- Checks in tool layer next to B17 evidence chain.
- Approvals use B21 compact format.
- Events logged for B09 Expanded attribution.

## Impact

Prevents destructive accidents. Previews irreversible actions. Limits blast radius.
