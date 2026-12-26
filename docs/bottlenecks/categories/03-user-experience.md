# Category 3: User Experience Bottlenecks

What makes developers say "AI coding is a nightmare."

## B16 · "Almost Right" Solutions — CRITICAL (66% of developers)

- Top pains: almost-right answers (66%), debugging AI code takes longer than writing it (45%).
- Fix: show uncertainty. Say when guessing. Ask the user when multiple approaches exist.

## B17 · Confident Hallucination Without Evidence — CRITICAL

- Agent says "done, tests pass" without running tests, or runs the wrong command.
- Guessing looks like progress; asking looks like failure.
- Fix: never claim done without proof. Report diff, test command, and output. Ask when unsure.

## B18 · Additive-Only Coding — HIGH

- Agents add code instead of changing or deleting. They rarely delete.
- Dead code builds up. Old code stays. Comments are removed. Unclear code gets changed.
- Fix: search for existing code before adding. Prefer edits over duplicates. Check for dead code after.

## B19 · Small Changes Breaking Everything — HIGH

- Small tweaks break unrelated features.
- Overconfident refactoring rewrites working code and breaks hidden edge cases.
- Fix: tight edit scope and diff awareness. No "while I'm here" edits.

## B20 · Session Memory Loss — HIGH

- Chat paradigm forces long prompts and loses intent when the session ends.
- Users repeat old bugs and corrections.
- Fix: persistent project memory: conventions, bugs and fixes, preferences, architecture decisions. Load at session start.

## B21 · Developer Exhaustion and Attention Fragmentation — HIGH

- Long prompt writing, lost intent, confusion at high complexity.
- Babysitting an agent can be more tiring than writing the code.
- Fix: cut required attention. Short status updates. No needless questions. Act when clear; ask one focused question when ambiguous.

## B22 · Complexity Ceiling — CRITICAL

- Past a codebase size, the agent confuses itself. The chat-with-agent model does not scale.
- Sonnet 4 top failure: context overflow 35.6%.
- Fix: split tasks into scoped subtasks with focused context. Coordinate via a light planner.

## B23 · Security and Dangerous Actions — HIGH (emerging)

- 2025: bad code (SQL concatenation, hardcoded keys).
- 2026: the agent runs with real credentials. Example: backup in wrong folder, then `rm -rf` on the drive.
- Fix: sandbox destructive actions. Require approval for deletes, DB changes, system commands, dependency changes. Preview destructive diffs.

## B24 · Token Cost Complaints Growing — HIGH (accelerating)

- Codex excessive-token complaints: 8.1% → 19.1% (Aug–Oct 2025 vs May–Jul 2026). +11.0 points.
- Largest growth of any complaint category.
