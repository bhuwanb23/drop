# B75 · Supply Chain Security Blindness — Solution

Severity: MEDIUM-HIGH. Category: 15 Domain-specific blind spots. Form: design only, no code.

## Problem

- B40 covers insecure code the agent writes. B75 covers risk from packages the agent installs.
- The agent can add dependencies, so it acts as a buyer. Risks:
  - Typosquatting: a near-miss name of a popular package.
  - Dependency confusion: a public package with the name of a private one.
  - Compromised legitimate package: a maintainer account or build pipeline hijacked.
  - Known CVE package: a vulnerable version gets installed because it resolves.
  - License conflict: for example AGPL in a closed-source product.
  - Abandoned package: no fixes will arrive.
- Installed packages run code at install time (scripts, native builds, build files) before anyone reviews them.

## Solution: Supply Chain Security Gate (SCSG)

### Principle: every new package is a security decision, checked before install

- The gate runs on names and versions before any install command executes.
- The PECL (B69) classifies installs as INTERACTIVE and pauses them. The SCSG intercepts between classification and execution.

### Gate 1 — Name check (local, under 1ms)

- Compare each new name by edit distance (Levenshtein) against the top 5000 packages in the same ecosystem.
- Distance 1: HIGH risk, block unless the package has a long download history.
- Distance 2: MEDIUM risk, flag for review.
- Also query first publish date and download count. Under 30 days old or under 100 total downloads -> HIGH flag and developer acknowledgment. These signals target new malicious packages and dependency confusion.

### Gate 2 — Vulnerability check (parallel queries, about 2s)

- Query OSV, GitHub Security Advisories, NVD, and ecosystem tools (cargo-audit, npm audit, pip-audit, govulncheck) for direct and transitive packages.
- CVSS response: 9.0–10.0 CRITICAL -> hard block. 7.0–8.9 HIGH -> block unless the developer overrides with a reason. 4.0–6.9 MEDIUM -> warn and ask. 0.1–3.9 LOW -> log.
- Also weigh reachability (is the vulnerable code on a path the project calls?), network exploitability, and fix availability.
- **Fix-first rule**: if a patched version exists in the same major range, install the patched version and tell the agent. Do not block a problem that the tool can solve.

### Gate 3 — Origin and provenance

- **Registry check**: the resolved registry must match the expected one. A private-namespace package that resolves from the public registry -> DEPENDENCY_CONFUSION.
- **Maintainer check**: recent owner change, or a maintainer account under 90 days old on a package with years of history -> HIGH flag.
- **Install script scan**: check for npm install scripts, `setup.py` custom commands, Rust `build.rs`, Go generate hooks. For new packages, scan the script text (no execution) for network calls, writes outside the package folder, reads of secrets or env vars, and download-then-run.

### Gate 4 — License compatibility (local matrix)

- Extract the SPDX id. Compare with the project license.
- MIT, BSD, Apache-2.0 conflict with AGPL, GPL (linking), SSPL, Commons Clause. GPL-2.0 conflicts with Apache-2.0 and LGPL-3. LGPL-2.1 conflicts with GPL-3. Proprietary conflicts with AGPL, GPL, LGPL, CC-BY-SA.
- Most conflicts -> WARN, because the developer knows the distribution context.
- AGPL in a closed-source commercial project -> BLOCK by default. This needs legal review, not agent judgment.
- Use the SPDX matrix. Do not attempt legal reasoning on edge cases.

### Gate 5 — Maintenance health

- Signals: no commit for over 2 years, more than 3 open security issues, under 10% response in 90 days, deprecation notice, archived repo.
- Any signal -> MAINTENANCE_RISK warning. The developer decides.
- Deprecation with a named successor -> offer to install the successor instead.

### Audit output and integration

- Each package gets a structured report with the result of all five gates and the final action (install, install patched version, block, ask).
- Results are cached in project memory (B45). Reuse if the version is unchanged and the cache is fresh: 7 days for CVE data, 30 days for other gates.
- GDES (B71) commit messages for manifest changes include `deps: add {package} for {purpose}` plus the audit summary.
- The gate covers a different surface from B40: B40 checks code the agent writes, SCSG checks code the agent imports.

## Impact (source estimates)

Typosquatting is blocked by the name gate. Vulnerable versions are replaced by patched ones. License risk appears before an obligation is created. Estimates come from the source, not from measurements.
