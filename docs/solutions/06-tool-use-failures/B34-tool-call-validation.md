# B34 · Tool Calling Errors — Solution

Severity: HIGH. Category: 6 Tool-use failures.

## Problem

ToolScan lists seven error types:
1. Insufficient API calls
2. Wrong argument values
3. Wrong argument names
4. Wrong argument types
5. Repeated calls with same arguments
6. Hallucinated function names (B33)
7. Invalid output formatting

## Solution: Three-stage validation pipeline, then deduplication

### Stage 1: Schema check (instant, zero tolerance)

- All required params present.
- No unknown params; suggest the closest valid name.
- Types match the schema.
- Enum values valid.

On failure: reject with a compact hint listing each error and the correct schema.

### Stage 2: Semantic check (values make sense)

- File path exists (for reads, lint, typecheck). On miss, offer closest path.
- write_file to a new path -> warning, not error.
- Entity reference resolves in the graph. On miss, fuzzy search (0.7) and suggest.
- Shell command passes the static command validator (B23). Blocked commands are errors; risky ones are warnings.
- Test names exist; fuzzy suggest on miss.

Errors -> reject. Warnings -> pass, but show them.

### Stage 3: Deduplication

- Hash normalized (tool + args).
- Exact duplicate -> return the cached result, do not run again.
- Semantic duplicate (for example `src/auth.py` vs `./src/auth.py`) -> return cached result.

```
validate_tool_call(call, phase):
  resolve name (B33) -> reject if not found/redirected
  schema check -> reject with hint
  semantic check -> reject with suggestions
  dedup -> return cached result
  return EXECUTE with warnings
```

### Retry budgets

| Error class | Max retries | When exhausted |
| --- | --- | --- |
| tool_resolution | 1 | skip and inform |
| schema | 2 | escalate to user |
| semantic | 2 | skip and inform |
| execution | 1 | log and continue |

Each key is per tool and error class. A bounded loop replaces endless correcting.

## Impact (source estimate)

Schema errors: 100% caught before run. Semantic errors: 90%+ caught with suggestions. Duplicates: 100% served from cache. Retry waste is capped.
