# OpenCode as a Foundation

Source: research synthesis.

## What it is

- A controllable, extensible coding environment.
- Multi-agent: Plan Agent (analysis), Build Agent (edits), General Agent (aux queries).
- Subagents run in child sessions, so their messages do not fill the main window.
- Custom agents can have their own model, prompt, and tool permissions.

## Modules

- LSP integration
- SQLite session store
- Multiple model providers
- Command execution, file search, code edits

## Interface

- Server exposes OpenAPI 3.1, which generates the official SDK.
- API covers sessions, messages, files, providers, tools, agents, and configuration.
- UI and agent logic are separate (client-server).

## Why it may beat JCode as the base

- Intelligence layers can be added on top of the runtime without forking the core.
- Clean separation makes changes easier.
- JCode speed still needs its own benchmark (see `investigations/jcode-architecture.md`).

## Key lesson

Rigorously apply separation of concerns.
