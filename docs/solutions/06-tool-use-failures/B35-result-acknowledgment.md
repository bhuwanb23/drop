# B35 · Result Ignoring — Solution

Severity: MEDIUM-HIGH. Category: 6 Tool-use failures.

## Problem

Three modes:
1. Tool-Skip: model says it called a tool, but no call ran.
2. Result-Ignore: model gets the result, then continues its old plan and ignores contradictions.
3. Output-Fabrication: model adds invented data to the result (fake passing tests, files not returned by search).

Cause: the model treats tool use as a performance ("I should call a tool here") instead of an input ("I need this data").

## Solution: Result-Acknowledgment Gate (RAG)

The model cannot produce its next response without showing it used the tool result. This is enforced by structure, not by prompts.

### 1. Inject results with key facts

- Tag each block with tool name and call_id.
- Add a "[KEY FACTS: ...]" line extracted from the output.
- Track it as a pending result.

### 2. Check the next response against pending results

Fabrication:
- Search result: files named in the response must be in the result or already known. Else HARD_BLOCK.
- Test result: pass/fail claims must match parsed output. Claim about a test not in the output -> HARD_BLOCK.

Ignore:
- Error result: the response must address the error. Else MUST_ADDRESS.
- Read result: if the new edit contradicts read key facts -> SHOULD_ADDRESS.

### 3. Tool-Skip detection

- Find action claims in the response ("I ran the tests...").
- If the implied tool has no matching executed call this turn -> reject. Tell the model to run the tool first.

### 4. Post-response checks in the turn pipeline

1. Tool-Skip check -> reject response.
2. Acknowledgment check -> reject (HARD_BLOCK) or warn (MUST_ADDRESS).
3. Clear pending results only after acceptance.

```
post_response_checks(response, session):
  if tool_skip(response, executed_calls): return REJECT
  ack = check_acknowledgment(response, pending_results)
  if not ack.passed: return REJECT or WARN
  pending_results.clear(); return ACCEPT
```

## Impact (source estimate)

Tool-Skip removed. Fabrication caught by reference check and hash. Errors must be addressed. Contradictions flagged before commit.
