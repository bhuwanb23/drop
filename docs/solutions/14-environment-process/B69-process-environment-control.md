# B69 · Interactive Process Handling Failure — Solution

Severity: MEDIUM. Category: 14 Environment and process. Form: design only, no code.

## Problem

Three distinct failure modes under one label:

1. **Prompt blocking**: a process waits for stdin (y/n, password, license). The tool has no stdin pipe. The process hangs until timeout and may leave a zombie holding locks or ports.
2. **Long build timeout**: a build or test run exceeds the tool timeout. The agent reads this as failure, retries, or "fixes" code that was building fine.
3. **Background process loss**: the agent starts a server or watcher and loses track of it. It may still run, may have crashed unseen, or may hold ports and files.

## Solution: Process Environment Control Layer (PECL)

### Principle: every process call has a declared interaction model

- The harness classifies each command before it runs. The agent does not pick the model.

### Interaction models

| Model | Use | Stdin | Timeout |
| --- | --- | --- | --- |
| ATOMIC | Quick, non-interactive: file ops, linters, single git commands | Closed | 10s; if exceeded, reclassify as BUILD and log |
| BUILD | Non-interactive but long: compile, install, full tests | Closed | Tiered (below). On timeout report BUILD_TIMEOUT with last output, not as a code failure |
| INTERACTIVE | May ask for input: package managers, installers, some DB tools | Non-interactive flags added before run; fixed answers if no flag exists | Same as BUILD after transformation |
| BACKGROUND | Long-running service: dev server, database, fixture daemon | Closed | 30s startup window to pass a health check |

### Non-interactive transformation

- For each INTERACTIVE command, the harness rewrites the command before execution. The agent never runs the raw command.
- Known families: npm, yarn, pnpm, pip, pip-compile, apt-get, brew, cargo install, gem, bundle, composer, helm, terraform, ansible. Add the tool's own non-interactive flag and set the CI-like env var where the tool needs it.
- `terraform apply` is also ELEVATED (B37 Tier 2) because it changes infrastructure. Ansible passwords come from the SEL vault.
- Unknown command: check its help text for a yes, non-interactive, batch, or quiet flag. If found, apply it. If not, block with CANNOT_TRANSFORM and list alternatives.

### Tiered timeout with progress signals

- Tier 1: 10s for ATOMIC.
- Tier 2: 5 minutes base for BUILD.
- Tier 3: while BUILD runs, watch output for progress (percent, file counts, compile units, download bars). A signal in the last 60s extends the deadline by 60s. No signal for 60s means stalled.
- Tier 4: at the deadline send SIGTERM, wait 5s, then SIGKILL. Record why: BUILD_KILLED_STALLED or BUILD_KILLED_HARD_TIMEOUT. Give the last output to the agent. A stalled build may be a deadlock or an infinite test loop, not a code error.
- Hard cap: 30 minutes. No build runs longer without a human.

### Background process registry (SQLite)

- Stored on disk so a crash does not lose it.
- Fields per process: PID, command, start time, lifecycle (transient or persistent), health check type and target (HTTP, file, PID, port), bound ports, working directory, redacted env, task ID, session ID.
- Before start: check bound ports against the registry and the OS. On conflict, block and name the holder PID.
- After start: poll health every 5s for 30s. Failure -> STARTUP_FAILURE with exit code and last output.
- Between turns: passive health checks. If a persistent process exits, inject a notice into the next turn: command, PID, exit code, uptime, last output. The agent cannot continue while its dependency is silently down.
- Session end: list processes from earlier sessions that still run. Report to the developer; the agent does not decide cleanup.
- Key rule: process health is a harness job. The agent does not spend turns polling its own server.

## Impact (source estimates)

Prompt hangs stop. Long builds are not reported as code failures. Background process state is always known. Estimates come from the source, not from measurements.
