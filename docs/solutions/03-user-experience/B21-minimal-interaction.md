# B21 · Developer Exhaustion — Solution

Severity: HIGH. Category: 3 User experience.

## Problem

- Babysitting an agent can be more tiring than writing the code.
- Causes: too many questions, too much output, constant correction, missing or verbose status.

## Solution: Minimal Interaction Protocol (MIP)

### Interaction policy

- Act when the task is clear.
- Max 1 clarifying question per task.
- Never ask about: tool versions, file locations, test commands, code style, language features. Detect these from env, graph, config, or memory.
- Only ask about: ambiguous requirements, trade-offs, destructive actions, scope changes.
- Output: max 3 status lines, show diffs not full code, no unasked explanations, checklist format.

### Compact progress checklist

```
[Task: Fix null check in validateToken]
  ✓ Located: src/auth/validate.ts -> validateToken()
  ✓ Plan: Add null guard before jwt.decode (1 file, 1 edit)
  ✓ Edit: Added null check at line 47
  ✓ Test: npm test auth - 14/14 passing
  ◻ Lint check
Status: Running lint...
```

No paragraphs. No "let me explain". Say what happened and what is next.

### Question gate

Before asking:
1. Never-ask topic -> auto-resolve and suppress.
2. Already asked this session -> reuse the answer.
3. Project memory has confidence > 0.8 -> answer from memory and suppress.
4. Second question for this task -> do not ask now; add as a note in the completion report.
5. Else allow the question.

### Ratio

Push status, pull decisions. Target 5 status updates for every question.

## Integration

- Question gate uses B20 memory.
- Progress uses B10 plan checklist.
- Output rules live in B05 system prompt.

## Impact

Source estimate: 50%+ less developer attention per task. Fewer questions, shorter updates.
