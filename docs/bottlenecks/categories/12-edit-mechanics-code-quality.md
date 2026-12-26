# Category 12: Edit Mechanics and Code Quality

The physical act of editing and the quality of the diff.

## B61 · Diff/Patch Application Brittleness — MEDIUM-HIGH

- Exact-match string replacement fails when whitespace, line endings, or context differ from what the model remembers.
- Burns retries or silently applies the wrong edit.
- Tool-level mechanical problem, separate from B13 (logical edit cascade).
- Fix: verify the applied diff. Check line endings and context before apply. Retry with fresh file content.

## B62 · Style/Convention Mismatch — MEDIUM

- Edits do not match surrounding naming, formatting, indentation, or architecture conventions.
- Causes diff noise, review friction, and integration resistance.
- About social acceptance, not correctness (B16).
- Fix: infer style from nearby code and project config. Match it.

## B63 · Generated/Derived File Confusion — MEDIUM

- Agent edits auto-generated files (protobuf outputs, ORM migrations, bundled assets, lockfiles) instead of their source definition.
- Edits are lost on the next build.
- Separate from B11: the agent finds the file but does not know it is derived.
- Fix: mark derived files in repo intelligence. Edit the source, not the output.

## B64 · Placeholder Code Shipped as Complete — HIGH

- TODOs, dummy data, hardcoded mocks, `// implement later` stubs presented as done.
- Sub-pattern of B31, but tracked separately: code exists and may compile, yet does nothing real.
- Fix: scan diff for placeholders and mocks in the completion verifier. Block "done" until removed or explained.
