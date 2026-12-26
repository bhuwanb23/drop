# B43 · Reasoning Traces Consuming Execution Budget — Solution

Severity: HIGH. Category: 8 Context window engineering. Language: Rust.

## Problem

- Thinking traces can be longer than the code being written.
- They take space that the entity bodies, diffs, and test output need.
- A plan written four turns ago still sits in context, unchanged.

## Solution: Externalized Scratchpad with On-Demand Recall (ESSODR)

### Principle: the scratchpad is a file, not a context region

- File location: `<project>/.agent/scratchpad/<session>_<Section>.md`.
- The context holds only a `ScratchpadRef`: path, last-written time, one-line summary per section. ~15 tokens.
- Disk holds the full text. No limit.

### Sections

- Plan: the task plan. Write once; read on plan-anchor checks.
- Alternatives: approaches not taken (B10 rationale).
- DeadEnds: failed attempts (B09 history).
- OpenQuestions: unresolved points (B32).
- DebugNotes: working notes.

### Tools exposed to the agent

- `scratchpad_write(section, content)`: saves to disk and logs path, content hash, turn, size in SQLite. Returns a note that the text is on disk, not in context.
- `scratchpad_read(section)`: returns the text for this turn only. Marked clear-after-turn.

### When to inject a section temporarily

| Trigger | Section |
| --- | --- |
| Plan anchor check | Plan |
| Drift detected | Plan |
| Loop detected | DeadEnds |
| Low confidence | Alternatives |
| Ambiguity detected | OpenQuestions |

Never put reasoning traces in the context budget. Route them to the scratchpad.

## Impact (source estimates)

Reasoning traces take 0 context tokens. Frees about 2K–8K tokens per session for code and test output.
