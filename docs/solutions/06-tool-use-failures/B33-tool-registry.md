# B33 · Tool Selection Hallucination — Solution

Severity: HIGH. Category: 6 Tool-use failures.

## Problem

Four failure modes:

1. Hallucinated tool: model invents a name not in the schema (for example `analyze_code_complexity`).
2. Wrong tool: tool exists but does not do the job (`search_text` when `graph_query` finds callers).
3. Missing tool awareness: model greps manually when `search_symbol` exists.
4. Unnecessary tool use: answer is already in context (see B36 for suppression).

Cause: training data has many API calls to tools this harness does not have. The model's prior beats its attention to the real schema.

## Solution: Strict Tool Registry with Selection Validation (STRSV)

### Registry as single source of truth

- No tool exists unless registered.
- Each tool is allowed in named phases (B25). Phase scope is set at register time.
- Alias map: common invented names -> real tool.
- `get_available(phase)` returns only that phase's tools.

### Resolve every tool call name

| Case | Status | Action |
| --- | --- | --- |
| Name in phase scope | FOUND | continue to validation |
| Name exists but not in this phase | WRONG_PHASE | reject + list available tools |
| Name is a known alias (and target in phase) | REDIRECTED | swap to real tool, tell the model |
| Name within edit distance 2 of a phase tool | DID_YOU_MEAN | reject + list close names |
| No match | HALLUCINATED | reject + list available tools |

### Alias examples

analyze_code / find_references / find_callers / get_function_definition -> graph_query
search_codebase -> search_text
run_command / execute_command / create_directory / install_package -> execute_bash
open_file / view_file -> read_file
modify_file / update_file / patch_file -> write_file
check_syntax -> lint_check
verify_types -> type_check

### Tool selection guidance per phase

Inject a short "what to use when" table, not just schemas.

ORIENT example:
- find entity -> graph_query(type=entity)
- find callers -> graph_query(type=callers)
- find text -> search_text
- find by meaning -> search_semantic
- read file -> read_file (only if graph is not enough)
- load conventions -> memory_load
- blocked here: writes, tests, commands

EXECUTE example:
- edit -> write_file
- targeted tests -> run_tests(tests=[names])
- lint -> lint_check
- types -> type_check
- shell -> execute_bash
- blocked here: search, exploration, unplanned reads

## Impact (source estimate)

Hallucinated and wrong-phase calls stop at the harness gate. Common wrong names are redirected. The model gets a when-to-use guide per phase.
