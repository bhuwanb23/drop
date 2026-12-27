# Phase 16 — MCP Server and Editor Integration

Goal: any MCP-compatible editor (Claude Desktop, Cursor, VS Code) can call the agent. The agent is a service, not only a CLI tool.

| Sub-phase | What gets built |
| --- | --- |
| 16.1 | `rmcp` server: expose the `run_task(description: string)` tool over MCP |
| 16.2 | stdio transport: standard MCP stdio for Claude Desktop and Cursor |
| 16.3 | Streamable HTTP transport: HTTP MCP for many clients at once, `agent serve --port 3000` |
| 16.4 | MCP resources: expose the project index as MCP resources (entity lookup, file read) |
| 16.5 | `agent serve`: starts as a daemon cleanly, PID file, clean shutdown |

## Phase 16 gate

- Claude Desktop can connect to the agent over stdio MCP.
- `run_task "fix the auth bug"` completes from inside Cursor.
- HTTP transport serves more than one task at a time.

## Related files

- `../README.md` — plan overview.
- `../../spec/integration.md` — I1 editor modes.
- `../../spec/config.md` — `[mcp]` fields.
