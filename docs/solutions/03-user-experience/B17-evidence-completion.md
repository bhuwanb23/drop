# B17 · Confident Hallucination Without Evidence — Solution

Severity: CRITICAL. Category: 3 User experience.

## Problem

- Agent says "done, tests pass" without running tests, runs the wrong command, or invents output.
- Three modes: Tool-Skip, Result-Ignore, Output-Fabrication.
- One caught false claim makes the developer stop trusting all claims and doubles review effort.
- Source cites 91.49% of visible resolutions need explicit user correction.

## Solution: Evidence-Mandatory Completion Protocol (EMCP)

The agent cannot claim completion. Only the harness can, from evidence.

### Evidence record

- diff + diff hash (tamper-evident)
- tests: command, exit code, output hash, summary, passing, failing, duration, timestamp
- lint: command, exit code, new and resolved warnings
- typecheck: command, exit code, errors
- verified flag, ordered evidence chain of tool call IDs

### Fabrication prevention: bind tool results at harness level

- Model never reports tool results itself.
- Harness runs the tool in the sandbox, captures stdout, stderr, exit code, duration, timestamp.
- Harness stores it in the evidence chain and injects it as a system-level tool result the model cannot edit.

```
execute_tool(call):
  res = sandbox.run(call)
  cap = {tool_call_id, stdout, stderr, exit_code, duration_ms, timestamp}
  evidence_chain.push(cap)
  inject_context(role=tool_result, tool_call_id=call.id, content=format(cap))
  return cap
```

### Completion gate (harness-side)

1. Diff must not be empty.
2. A test run must exist in the evidence chain.
3. The last test run must exit 0.
4. The last test run must be after the last edit (not stale).
5. Re-run lint and typecheck on changed files.
6. All pass -> COMPLETE with evidence. Else -> INCOMPLETE with gaps.

### Developer report

Show changes, test command and counts, run time, "after last edit" mark, lint, types, confidence, checkpoint. Every line maps to a tool_call_id the developer can audit.

## Integration

- Evidence chain from the tool layer.
- Confidence from B04 PEVG.
- Diff from B09 git checkpoints.
- Test list from B15 impact map.

## Impact

Removes fabricated claims by design. Gives an auditable chain. Cuts review burden.
