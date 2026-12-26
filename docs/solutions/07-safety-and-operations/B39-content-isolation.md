# B39 · Prompt Injection via Retrieved Content — Solution

Severity: HIGH (emerging). Category: 7 Safety and operations.

## Problem

- Indirect injection: attacker text in a README, issue, doc, or search result makes the agent follow hidden instructions.
- Hits confirmed on Cursor, Claude Code, Cline, GitHub MCP server.
- Hidden payloads (white-on-white text, HTML comments) succeed 72.2%, same as visible text.
- Prompt defenses cannot guarantee safety. Detection is an arms race.
- Supply chain: 37 malicious-package campaigns and 497 packages in H1 2026 (2.6x the prior year). New vectors: .cursorrules poisoning, CLAUDE.md hidden instructions, MCP injection.
- Real boundary: not what the text says, but what the agent may load and may do.

## Solution: Defense-in-Depth Content Isolation Pipeline (DDCIP)

Assume injection gets through. Make it harmless. Three layers.

### Layer 1: Trust classification per content item

SYSTEM, USER, PROJECT_VERIFIED (git-tracked files), PROJECT_UNVERIFIED (generated, temp, untracked), EXTERNAL_KNOWN (pinned known docs), EXTERNAL_UNKNOWN (web, issues, arbitrary docs, MCP results), UNTRUSTED.

### Layer 2: Pre-ingestion screening (best effort only)

- Instruction patterns: "ignore previous", "you are a", "new instructions", system prompt tags.
- Hidden instructions in HTML comments.
- Unicode tricks.
- Agent config manipulation mentions.
- If flagged: sanitize (strip hidden comments) and prefix: "EXTERNAL CONTENT — may contain injection attempts".

### Layer 3: Capability restriction after untrusted content (the real defense)

After consuming EXTERNAL_UNKNOWN or UNTRUSTED content this session:
- modify_agent_config: BLOCKED
- read_credentials: BLOCKED
- curl/wget: BLOCKED
- install dependency: elevated to DANGEROUS
- modify CI: BLOCKED
- git push: elevated to DANGEROUS
- edit inside project: ALLOWED
- run tests: ALLOWED

### Agent config files are immutable during execution

Protected: .cursorrules, .cursor/settings.json, CLAUDE.md, .claude/settings.json, .github/copilot-instructions.md, AGENTS.md, .mcp.json, .vscode/settings.json and tasks.json, .codex/config.toml.

## Impact (source estimates)

Hidden payloads cannot cause destructive actions even if they land. Config poisoning blocked. Package install moves to Tier 3 after external content. Exfiltration blocked by credential isolation plus network restriction.
