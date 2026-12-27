# Tool Catalog (A2)

Source: response 21, Part 3, A2. There are 16 tools. Each tool has one phase scope.

Phase scope key: O = ORIENT, P = PLAN, X = EXECUTE, V = VERIFY.

## Summary table

| # | Tool | Phases | Harness layer |
| --- | --- | --- | --- |
| 1 | `search_code` | O, P, X | Knowledge Layer: BM25 + semantic search |
| 2 | `get_entity` | O, P, X, V | Knowledge Layer |
| 3 | `get_file` | O, P, X | GCD (graduated context delivery) |
| 4 | `get_callers` | O, P, X, V | Knowledge Layer call graph |
| 5 | `get_dependencies` | O, P | Knowledge Layer dependency graph |
| 6 | `get_schema` | O, P, X | SAMI |
| 7 | `list_files` | O, P | Respects `.gitignore` |
| 8 | `run_command` | X | PECL |
| 9 | `edit_file` | X | EIL |
| 10 | `create_file` | X | EIL stage 4 |
| 11 | `run_tests` | X, V | BARD |
| 12 | `git_status` | X, V | Git |
| 13 | `git_diff` | X, V | Git |
| 14 | `git_commit` | X | GDES |
| 15 | `install_package` | X | SCSG |
| 16 | `task_complete` | V | DDE, TIG, BARD, SCSG, EIL |

## 1. `search_code`

```json
{
  "name": "search_code",
  "description": "Search the codebase using semantic + BM25 hybrid retrieval. Returns entity signatures (not full bodies) by default.",
  "phase_scope": ["ORIENT", "PLAN", "EXECUTE"],
  "parameters": {
    "query": { "type": "string", "description": "Natural language search query" },
    "scope": { "type": "string", "enum": ["signatures", "bodies", "files"], "default": "signatures" },
    "limit": { "type": "integer", "default": 10, "maximum": 30 }
  }
}
```

## 2. `get_entity`

```json
{
  "name": "get_entity",
  "description": "Get the definition of a specific function, struct, class, or module by qualified name.",
  "phase_scope": ["ORIENT", "PLAN", "EXECUTE", "VERIFY"],
  "parameters": {
    "name": { "type": "string", "description": "Fully qualified entity name, e.g. auth::token::validate" },
    "include_body": { "type": "boolean", "default": false, "description": "Include full body. Default: signature only." }
  }
}
```

## 3. `get_file`

```json
{
  "name": "get_file",
  "description": "Get file contents. Subject to GCD: returns signature-level view unless full=true.",
  "phase_scope": ["ORIENT", "PLAN", "EXECUTE"],
  "parameters": {
    "path": { "type": "string" },
    "full": { "type": "boolean", "default": false },
    "lines": {
      "type": "object",
      "properties": { "start": { "type": "integer" }, "end": { "type": "integer" } },
      "description": "Line range (optional)"
    }
  }
}
```

## 4. `get_callers`

```json
{
  "name": "get_callers",
  "description": "Find all callers of a function or users of a type. Uses the call graph — O(1) lookup.",
  "phase_scope": ["ORIENT", "PLAN", "EXECUTE", "VERIFY"],
  "parameters": {
    "entity_name": { "type": "string" },
    "depth": { "type": "integer", "default": 1, "maximum": 3, "description": "Transitive depth" }
  }
}
```

## 5. `get_dependencies`

```json
{
  "name": "get_dependencies",
  "description": "Get all entities this entity depends on. Returns the dependency subgraph.",
  "phase_scope": ["ORIENT", "PLAN"],
  "parameters": {
    "entity_name": { "type": "string" },
    "include_external": { "type": "boolean", "default": false }
  }
}
```

## 6. `get_schema`

```json
{
  "name": "get_schema",
  "description": "Get database schema information: tables, columns, constraints, foreign keys, indexes.",
  "phase_scope": ["ORIENT", "PLAN", "EXECUTE"],
  "parameters": {
    "table": { "type": "string", "description": "Specific table name, or omit for full schema summary" },
    "detail": { "type": "string", "enum": ["summary", "full", "migration_history"], "default": "summary" }
  }
}
```

## 7. `list_files`

```json
{
  "name": "list_files",
  "description": "List files in a directory. Respects .gitignore. Use search_code instead for finding code.",
  "phase_scope": ["ORIENT", "PLAN"],
  "parameters": {
    "path": { "type": "string", "default": "." },
    "pattern": { "type": "string", "description": "Glob pattern filter, e.g. '**/*.rs'" }
  }
}
```

## 8. `run_command`

```json
{
  "name": "run_command",
  "description": "Run a shell command. PECL wraps execution: interactive flags auto-injected, timeouts applied, background processes tracked.",
  "phase_scope": ["EXECUTE"],
  "parameters": {
    "command": { "type": "string", "description": "Full command string. No shell injection — split on spaces, no shell=true." },
    "working_dir": { "type": "string", "default": "." },
    "background": { "type": "boolean", "default": false, "description": "Register as background process (servers, daemons)" },
    "purpose": { "type": "string", "description": "Required if background=true. Describes what this process is for." }
  }
}
```

## 9. `edit_file`

```json
{
  "name": "edit_file",
  "description": "Edit an existing file. EIL wraps: derived-file check, freshness check, 6-stage fuzzy match, style normalization, placeholder scan.",
  "phase_scope": ["EXECUTE"],
  "parameters": {
    "path": { "type": "string" },
    "old_content": { "type": "string", "description": "Exact content to replace (fuzzy matching applied if exact fails)" },
    "new_content": { "type": "string", "description": "Replacement content" },
    "reason": { "type": "string", "description": "Why this edit is being made (logged in action trace)" }
  }
}
```

## 10. `create_file`

```json
{
  "name": "create_file",
  "description": "Create a new file. EIL Stage 4 (placeholder scan) runs before the file is committed.",
  "phase_scope": ["EXECUTE"],
  "parameters": {
    "path": { "type": "string" },
    "content": { "type": "string" },
    "reason": { "type": "string" }
  }
}
```

## 11. `run_tests`

```json
{
  "name": "run_tests",
  "description": "Run tests. BARD classifies every failure: NEW_FAILURE/PRE_EXISTING/NEWLY_FLAKY/KNOWN_FLAKY. Only NEW_FAILURE requires agent action.",
  "phase_scope": ["EXECUTE", "VERIFY"],
  "parameters": {
    "targets": {
      "type": "array",
      "items": { "type": "string" },
      "description": "Test names or file paths. Empty = run all covering tests from plan."
    },
    "include_flaky": {
      "type": "boolean",
      "default": false,
      "description": "Include KNOWN_FLAKY tests in pass/fail determination"
    }
  }
}
```

## 12. `git_status`

```json
{
  "name": "git_status",
  "description": "Show current git state: staged files, unstaged changes, branch, ahead/behind.",
  "phase_scope": ["EXECUTE", "VERIFY"],
  "parameters": {}
}
```

## 13. `git_diff`

```json
{
  "name": "git_diff",
  "description": "Show diff of staged or unstaged changes.",
  "phase_scope": ["EXECUTE", "VERIFY"],
  "parameters": {
    "staged": { "type": "boolean", "default": false },
    "path": { "type": "string", "description": "Limit to specific file (optional)" }
  }
}
```

## 14. `git_commit`

```json
{
  "name": "git_commit",
  "description": "Commit staged changes. GDES applies: scope validation, message quality, branch safety, protected-work isolation, Co-Author injection.",
  "phase_scope": ["EXECUTE"],
  "parameters": {
    "message": { "type": "string", "description": "Commit message. GDES validates and may reformat per project convention." }
  }
}
```

## 15. `install_package`

```json
{
  "name": "install_package",
  "description": "Install a package. SCSG runs all 5 gates before installation: name/CVE/provenance/license/maintenance.",
  "phase_scope": ["EXECUTE"],
  "parameters": {
    "package": { "type": "string", "description": "Package name and optional version, e.g. 'serde@1.0'" },
    "ecosystem": { "type": "string", "enum": ["cargo", "pip", "npm", "yarn", "pnpm", "gem", "go"], "description": "Package ecosystem" }
  }
}
```

## 16. `task_complete`

```json
{
  "name": "task_complete",
  "description": "Declare the task complete. DDE gate checks all criteria before accepting: ENTITY_EDITED + CALLER_UPDATED + TESTS_PASS + LINT_PASS. BLOCKER findings from TIG/BARD/SCSG/EIL reject the claim.",
  "phase_scope": ["VERIFY"],
  "parameters": {
    "summary": { "type": "string", "description": "One paragraph: what was done and why it solves the task" },
    "entities_modified": { "type": "array", "items": { "type": "string" } },
    "tests_added": { "type": "array", "items": { "type": "string" } }
  }
}
```

## Related files

- `../architecture/breakdown/layers/05-tool-reliability.md` — tool pipeline.
- `../solutions/06-tool-use-failures/` — TRL, PECL, SCSG, GDES, SAMI.
