# Category 6: Tool-Use Failures

How agents misuse tools themselves.

## B33 · Tool Selection Hallucination — HIGH

- Agent picks a non-existent, irrelevant, or wrong tool, or misjudges if a tool is needed.
- Four forms: existing but wrong tool, hallucinated tool, missing a required tool, overusing tools when reasoning is enough.
- Fix: check tool availability before calling. Never invent tool names. Say "I have no tool for this."

## B34 · Tool Calling Errors (Right Tool, Wrong Parameters) — HIGH

- ToolScan has seven types: too few calls, wrong argument values, wrong argument names, wrong argument types, repeated calls, wrong function names, invalid output format.
- Calling hallucinations: malformed schemas, missing parameters, invalid values, wrong meaning with valid syntax.
- Fix: schema-validate every call before execution. Reject and regenerate bad calls.

## B35 · Result Ignoring — MEDIUM-HIGH

- Three modes: Tool-Skip (no valid executed call), Result-Ignore (calls tool, does not use the data), Output-Fabrication (adds invented structured data).
- Fix: after each tool call, require the agent to use the real result in its next step. Address errors and odd output; do not proceed as planned.

## B36 · Unnecessary Tool Use — MEDIUM

- Unnecessary-Tool-Use: model calls a tool when a direct answer is correct.
- Fix: before a tool call ask: "Can I answer from current context?" Code already in context needs no read. Known conventions need no grep.
