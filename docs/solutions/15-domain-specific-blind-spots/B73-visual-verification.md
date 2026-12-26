# B73 · Visual/UI Verification Gap — Solution

Severity: HIGH. Category: 15 Domain-specific blind spots. Form: design only, no code.

## Problem

- For UI work, the agent reads source (HTML, CSS, JS, templates) but the user sees rendered pixels. The render is produced by layout engines, CSS cascade, breakpoints, event handlers, and animation state.
- Bugs invisible from source: overlapping elements at one viewport, broken responsive breakpoints, visual regressions in untouched components from a shared CSS change, broken interaction state (dropdown closes, focus trap, z-index), and dev vs production render differences.
- Without a render environment, visual verification is guesswork. Browser and screenshot tools are the agent's eyes.

## Solution: Visual Verification Pipeline (VVP)

### Principle: UI changes need a real render check, equal to running tests

### UI-affecting task detection

Classify the task with the knowledge graph. A change is UI-affecting if the edit set hits any of:

- Style files (`.css`, `.scss`, `.sass`, `.less`, `.styled.*`, `.module.css/.scss`), markup or component files (`.html`, `.jsx`, `.tsx`, `.vue`, `.svelte`).
- Files that import a UI library (React, Vue, Angular, Svelte, Solid).
- Theme files, CSS custom properties, Tailwind config, resets, design tokens.
- Component stories (`.stories.*`).
- Server templates (Django, Rails ERB, Jinja2).

No UI overlap -> VVP is off. No cost for backend-only tasks.

### Four render layers

1. **Headless browser (Playwright/Chromium)**: render the page at breakpoints 375, 768, 1024, and 1440 px. Capture screenshots, console errors, uncaught exceptions, and run registered interaction scripts. The browser process is registered in the PECL registry (B69).
2. **CSS computation** (fast fallback, under 100ms): compute effective styles for changed elements without a browser. Flag zero-size elements, overflow, z-index conflicts, and low contrast (WCAG AA: 4.5:1 normal text, 3:1 large text). Less complete: it cannot see JS-driven state.
3. **Visual regression**: when a screenshot baseline exists (Chromatic, Percy, Playwright, Cypress, Storybook), compare pixels. Report changed pixel count, percentage, and the components and viewports. Changes under 1% (source estimate) in untouched components are flagged as possible unintended regressions. Changes in edited components need the agent to confirm intent. Update the baseline only after the developer confirms.
4. **Accessibility (axe-core)**: run on every UI-affecting change. Checks alt text, ARIA roles, contrast, form labels, focus traps, landmarks, heading order. Violations are BLOCKER findings for the DDE gate.

Storybook projects render each changed component in isolation using its stories: documented states, breakpoints, interaction tests, and per-state a11y.

### Output to the verification chain

The VVP adds a structured report to the VFEP (B48) evidence chain:

- Task class and render layer used.
- Console errors and uncaught exception counts.
- Accessibility violations, each marked BLOCKER.
- Visual regressions: expected (edited component) or unexpected (untouched component, WARNING, needs developer review).
- Screenshot count and file references.

The DDE cannot issue completion evidence while an accessibility BLOCKER is open.

### Latency and context cost control

- **Targeted render**: only the edited component and its parent components, up to 2 levels. Not the whole app.
- **Parallel viewports**: all four sizes render at once.
- **Lazy screenshots**: screenshots stay as file references, not inline image data. The agent gets a summary and opens a screenshot only when the report shows a problem. A clean run needs no image tokens.
- **Layer escalation**: start with CSS computation, escalate to the browser only on a detected issue or JS-driven visual logic.

## Impact (source estimates)

UI bugs are found from rendered output, not inferred from code. Accessibility regressions block completion. Visual regressions are detected without manual review. Estimates come from the source, not from measurements.
