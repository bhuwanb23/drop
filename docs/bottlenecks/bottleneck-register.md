# Bottleneck Register

These are research hypotheses. They are not confirmed flaws in JCode or in any competitor.

| ID | Potential bottleneck | What to investigate | Priority |
| --- | --- | --- | --- |
| B01 | Context pollution | Unnecessary files, logs, and tool outputs entering prompts | Critical |
| B02 | Repeated repository reading | Same files retrieved again and again across tasks and tool calls | Critical |
| B03 | Inefficient tool execution | Sequential calls that could run in parallel | High |
| B04 | Excessive reasoning | Strong models used for trivial tasks | Critical |
| B05 | Poor codebase understanding | Missing cross-file dependencies and impact relationships | Critical |
| B06 | Context compression errors | Important facts lost during summarization | Critical |
| B07 | Unproductive agent loops | Repeated attempts with no real progress | Critical |
| B08 | Weak failure recovery | Repeating failed fixes instead of finding the cause | High |
| B09 | Multi-agent overhead | Duplicate context, conflicting edits, coordination cost | High |
| B10 | Inefficient code editing | Large rewrites instead of small patches | High |
| B11 | Weak persistent memory | Relearning repo conventions and past solutions | High |
| B12 | Unnecessary model calls | LLM inference used for deterministic work | Critical |
| B13 | Verification overhead | Expensive tests run when targeted checks are enough | High |
| B14 | Stale repository intelligence | Graph or index not updated after edits | High |
| B15 | Cache inefficiency | Low prefix-cache reuse, repeated prompt processing | High |
| B16 | Inference bottlenecks | Prefill, decoding, queueing, KV-cache pressure | High |
| B17 | Poor task decomposition | Too much planning, badly scoped subtasks | High |
| B18 | Unreliable experience learning | Reusing wrong or unverified lessons | High |
| B19 | Tool-output inefficiency | Huge outputs from grep, builds, and test runners | High |
| B20 | Missing observability | Cannot explain where tokens, time, and money went | Critical |

## First milestone

Find which bottlenecks are real, how severe they are, and whether existing systems already solve them.
