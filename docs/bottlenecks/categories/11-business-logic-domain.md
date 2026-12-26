# Category 11: Business Logic and Domain Failures

Agents fail at a higher level than code.

## B54 · Lazy Code Heuristics — HIGH

- Correct understanding, wrong implementation.
- Three types: lazy heuristics, hallucinations (correct code, wrong world model), ignored constraints (rules dropped before reasoning).
- In medium and some hard scenarios the agent gives feasible but weak answers: most constraints met, but not the most cost-effective outcome.
- Fix: check the plan against all stated constraints before coding.

## B55 · Cross-File Dependency Blindness — HIGH

- Agents edit only the file the user named, breaking hidden contracts with other files.
- Worst when dependencies are not visible from the edited file (project structure, build system, runtime behavior).
- Fix: use the knowledge graph to list dependent files before editing.

## B56 · Four Deeper Structural Limitations — CRITICAL

- Failure modes cluster around four limits: missing runtime context, long-horizon coherence loss, missing judgment for implicit constraints, missing domain expertise.
- Error probability adds up across many decisions.
- Fix: answer each limit explicitly in design (runtime tools, checkpoints, constraint checks, domain notes).

## B57 · Over-Engineering Simple Changes — MEDIUM-HIGH

- Agent refactors the whole component, adds three abstractions, and writes a 40-line comment.
- Fowler's catalog names "overengineering and unnecessary features" as a top-three recurring failure.
- Fix: scope enforcer. Smallest change that meets the task.

## B58 · API Hallucination — HIGH

- Agent invents APIs that do not exist.
- "Functional hallucination": structurally plausible but semantically wrong action, not a false statement.
- Fix: check API existence against docs, types, or the codebase before use.

## B59 · Developer Skill Degradation — MEDIUM (long-term)

- AI-assisted group finished slightly faster, not significantly.
- Later mastery quiz: AI group 50%, hand-coding group 67%. Largest gap: debugging.
- Fix: keep explanations and verification steps; do not hide the reasoning.

## B60 · Verification Fatigue (Human Side) — HIGH

- "When Help Hurts: Verification Load and Fatigue with AI Coding Assistants."
- Multi-agent shifts work: less implementation, more architecture, specification, and verification.
- Fix: cut review load with automated checks and short, clear diffs.
