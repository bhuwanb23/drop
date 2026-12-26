# B62 · Style/Convention Mismatch — Solution

Severity: MEDIUM. Category: 12 Edit mechanics and code quality. Form: design only, no code.

## Problem

- CodeRabbit study of 470 PRs: AI code has about 1.7x more defects and nearly 2x more naming and style errors than human code (source estimates).
- Reviewers spend attention on indentation and casing instead of design.
- A rule in prose is a suggestion, not a gate. The model reads "4-space indent" and still emits tabs once it is deep in logic.
- Style compliance must be enforced at tool level.

## Solution: Formatter-First Style Enforcement (FFSE)

### Principle: run the formatter, do not write prompts

- If a machine can check a rule, the build checks it.
- The model writes code in whatever style it likes. The harness fixes style silently before the edit is final. The model never sees style as a task.

### Style Profile (built before any edit in that language/module)

1. Config files, highest authority: .editorconfig, .prettierrc, pyproject.toml [tool.ruff], .eslintrc, rustfmt.toml, .clang-format.
2. .gitattributes: language markers and line endings.
3. Surrounding code sample (fallback if no config): sample N nearby entities in the module from the graph. Count indentation, naming (camelCase, snake_case, PascalCase), quotes, trailing commas. Majority wins.

Profile holds: indent (tabs or spaces, size), line endings, quote style, naming per entity type, import order, trailing comma, max line length, comment style.

### Pipeline (after edit, before commit)

1. Run the project formatter: Ruff, Prettier, rustfmt, gofmt, clang-format, dotnet format. Formatter output replaces raw edit.
2. Naming check (Tree-sitter): every new identifier against the profile. Flag with the expected pattern. Formatters usually miss naming.
3. Diff noise check: if the formatter changes lines the agent did not touch, keep only the modified lines. A one-line fix must stay a one-line diff.

### Classify violations and respond

- Auto-fixed silently: whitespace, indentation, line endings, quotes, trailing commas.
- Flag and offer fix: naming. Example: `getUserData` in a snake_case project -> ask once: "Renamed to get_user_data. Accept?"
- Flag for human: design conventions. `dict` where project uses TypedDict; stdlib logging where project uses structlog. Auto-fix may not be safe.

### Gate, not prompt

Violations that survive the formatter and naming check above the threshold block the commit. Not a warning.

## Impact (source estimates)

Style errors fall to formatter tolerance. Reviewer attention moves from indentation to design.
