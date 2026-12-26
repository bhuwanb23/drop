# Shared Domain Perception Extension Layer (DPEL) for B73–B75

Design only, no code. Brings signals into the agent's evidence chain that code reading, serial tests, and process output cannot show.

## Principle

The three blind spots are not reasoning errors. They are limits of what the agent can perceive: rendered pixels (B73), timing interleaving (B74), and the external supply chain (B75). Each needs a new sensor, not a better argument.

## Task classification

Runs on the modified entity set before the layer activates:

- **UI-AFFECTING** (B73 - VVP on): edit set touches style or component files, UI library imports, theme or token files, component stories, or templates.
- **CONCURRENCY-RELEVANT** (B74 - CSAS on): edit set uses tasks, threads, async, locks, atomics, or channels.
- **NEW DEPENDENCY** (B75 - SCSG on): a PECL-intercepted install, or a manifest change that adds a package name.

## Stage order

### B73 Visual Verification Pipeline (VVP), UI tasks only

1. Layer 2 first: CSS computation (under 100ms). Check zero-size, overflow, z-index, contrast.
2. Layer 1 on CSS issues or JS visual logic: headless Chromium at 375, 768, 1024, 1440 px. Target the changed component and parents up to 2 levels. Run viewports in parallel. Capture console errors and uncaught exceptions.
3. Layer 3 if a baseline exists: pixel diff. Edited components -> confirm intent. Untouched components -> WARNING for developer review.
4. Layer 4 always: axe-core accessibility. Violations -> BLOCKER.
5. Storybook projects use per-story renders for component states.
6. Report goes to VFEP evidence. Screenshots stay as file references, opened on demand.

### B74 Concurrency Safety Analysis (CSAS), concurrent code only

7. Layer 1 static patterns on the concurrency subgraph: TOCTOU, mutex-free shared state, lock ordering, async closure capture, dropped future or promise, compound atomics. HIGH -> BLOCKER, MEDIUM -> WARNING.
8. Layer 2 runtime detectors: Loom or ThreadSanitizer (Rust), `-race` (Go), concurrent gather (Python asyncio), raised worker count or Playwright concurrency (JS/TS). Confirmed race -> BLOCKER.
9. Layer 3 on HIGH or confirmed race: targeted stress at 10x–100x for 30s. Deadlock timeout -> BLOCKER.
10. Report goes to VFEP evidence. TETIS mutation adds "remove sync primitive" for concurrent code.

### B75 Supply Chain Security Gate (SCSG), installs and new packages

11. Gate 1 name check: edit distance to top 5000, age, downloads.
12. Gate 2 vulnerabilities: OSV, GHSA, NVD, ecosystem tools. Fix-first: auto-install patched version. CRITICAL -> hard block. HIGH -> block unless overridden.
13. Gate 3 provenance: registry origin, maintainer age, install script scan.
14. Gate 4 license: SPDX matrix; AGPL in closed-source commercial -> block.
15. Gate 5 maintenance: commit age, open security issues, deprecation, successor offer.
16. Cache result in project memory. GDES commit text gets a deps line plus audit summary.

## Shared data (`.agent/agent.db`)

`visual_regression_baselines`, `concurrency_graph`, `package_audit_cache`, `license_compatibility_matrix`, `vulnerability_db_cache`, `popular_package_names`.

## Links

- **Category 7 (B40)**: B40 scans code the agent writes; SCSG (B75) scans code the agent imports. Together they close the output perimeter.
- **Category 9 (B48 VFEP)**: CSAS sits at Layer 2.5 (after targeted tests, before typecheck); VVP sits at Layer 3.5 (after typecheck). Both add evidence to the completion gate.
- **Category 13 (B65 TETIS)**: TETIS checks for weakened tests; CSAS checks whether tests can detect races at all. Mutation adds a sync-removal mutant.
- **Category 14 (B69 PECL)**: SCSG intercepts installs from PECL; VVP registers Playwright as a background process; CSAS stress runs use PECL timeouts.
- **Category 11 (B59 SPCP)**: VVP shows CSS reasoning next to the rendered result, so the developer keeps their own visual understanding.

## Impact (source estimates)

| Bottleneck | Solution | Mechanism | Estimate |
| --- | --- | --- | --- |
| B73 | VVP | 4 render layers, targeted renders, file-ref screenshots, a11y as BLOCKER | UI bugs seen in rendered output; a11y regressions blocked |
| B74 | CSAS | Concurrency subgraph, native race detectors, 30s stress, timeout deadlock check | Races and deadlocks that pass serial tests are caught |
| B75 | SCSG | Pre-install 5-gate audit, fix-first, audit cache | Typosquatting blocked, CVEs patched or blocked, license risks shown early |

Numbers are source estimates, not measured.
