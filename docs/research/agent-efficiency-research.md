# Agent Efficiency Research Synthesis

Source: agent response, stored as-is. This is evidence-based guidance for an efficiency-first coding agent.

## 1. Core problem confirmed

Coding agents spend too many tokens on the wrong work.

- In Mini SWE-Agent with Claude Sonnet 4.5 on SWE-Bench Verified, read operations dominate token use at 76.1%.
- Most session tokens go to three things: re-sent history, broad file reads, and verbose output fed into later steps.
- This confirms B01, B02, and B19 as real and severe.

## 2. Token reduction is not the same as cost reduction

- Paper "Token Reduction Is Not Cost Reduction" (arXiv 2026) warns against mixing these metrics.
- A cheaper token rate or shorter answer helps only if the task still succeeds.
- Principle D02 (optimize verified outcomes, not token count) is the most important decision.

## 3. Layered intelligence architecture

The agent must be dynamic, not static.

### Layer 1: Repository intelligence (B02, B05, B14)

- 2026 Codebase-Memory study: a Tree-sitter knowledge graph exposed over MCP cut token use ~10x and tool calls 2.1x across 31 repos.
- Graph-based indexing can cut tokens ~10x versus file-by-file exploration.

| Component | Purpose | Maturity |
| --- | --- | --- |
| Tree-sitter AST graphs | Structural parsing for 66+ languages | Production-ready |
| Knowledge graphs via MCP | Expose structure to any agent | Emerging standard |
| LSP integration | Symbol navigation, go-to-definition | Production-ready |
| Incremental updates | Keep graph current after edits (B14) | Active research |

### Layer 2: Context engineering (B01, B06, B15)

- Near-term wins: `/compact` and `/clear` discipline, short instruction files, prompt caching (90% discount).
- Next tier: compress verbose tool outputs, graph retrieval instead of exploratory reads, output compression.
- SWE-Pruner: a lightweight, context-aware pruning method. It removes accumulated redundant context without adding much latency.

### Layer 3: Adaptive reasoning (B04, B07, B12, B17)

- Use the cheapest model and effort that reliably finishes the task.
- Cheap models for text edits, simple pages, routine changes.
- Strong models for hard debugging, unknown architecture, or repeated failures.
- Write a reusable script for repeated steps. Deterministic code uses no model tokens.

### Layer 4: HERO-style training (B04, B07 at model level)

- HERO = HiErarchical ReinfOrcement learning.
- It couples hierarchy policy optimization with multi-granularity credit assignment.
- It targets a good trade-off between resolution rate and token efficiency.
- It prioritizes task resolution first. Efficiency is optimized only after enough solving skill exists.
- It rewards concise reasoning and penalizes unproductive turns using turn-level entropy.
- This is the closest match to the "Prime Loop" idea. Safety rule: never trade correctness for efficiency.

## 4. Foundation decision (D03)

### OpenCode

- Controllable, extensible programming environment.
- Multi-agent design: Plan Agent (analysis), Build Agent (edits), General Agent (aux queries).
- Modular: LSP integration, SQLite session store, many model providers, file search, command execution, code edits.
- Subagents run in child sessions, so their messages do not fill the main window.
- Custom agents can have their own model, prompt, and tool permissions.
- Server exposes OpenAPI 3.1, which generates the official SDK. The SDK covers sessions, messages, files, providers, tools, agents, and configuration.
- Lesson: keep UI separate from agent logic (client-server).

### Why OpenCode may beat JCode as a base

- Intelligence layers can be built on top of its runtime without forking the core.
- Separation of concerns makes it easier to adapt.

## 5. Architecture diagram

```
┌─────────────────────────────────────────────────────────┐
│                    YOUR AGENT                           │
├─────────────────────────────────────────────────────────┤
│  INTELLIGENCE LAYER (what you build)                    │
│  ┌─────────────┐  ┌──────────────┐  ┌───────────────┐  │
│  │ Repo Graph   │  │ Context      │  │ Adaptive      │  │
│  │ (Tree-sitter │  │ Engineering  │  │ Model Router  │  │
│  │ + KG + MCP)  │  │ (Pruning +   │  │ (Cheap→Strong │  │
│  │              │  │  Caching +   │  │  escalation)  │  │
│  │  Solves:     │  │  Compaction) │  │               │  │
│  │  B02,B05,B14 │  │  B01,B06,B15 │  │  B04,B12,B17  │  │
│  └─────────────┘  └──────────────┘  └───────────────┘  │
│  ┌─────────────┐  ┌──────────────┐  ┌───────────────┐  │
│  │ Experience   │  │ Loop         │  │ Observability │  │
│  │ Memory       │  │ Detection &  │  │ (Token/cost/  │  │
│  │ (Verified    │  │ Recovery     │  │  time traces) │  │
│  │  lessons     │  │ (HERO-style  │  │               │  │
│  │  only)       │  │  turn-level  │  │  Solves: B20  │  │
│  │  B11,B18     │  │  signals)    │  │               │  │
│  │              │  │  B07,B08     │  │               │  │
│  └─────────────┘  └──────────────┘  └───────────────┘  │
├─────────────────────────────────────────────────────────┤
│  RUNTIME LAYER (extend, don't rebuild)                  │
│  OpenCode / or lightweight custom runtime               │
│  ┌──────────┐ ┌──────────┐ ┌──────────┐ ┌──────────┐   │
│  │ Tool     │ │ Session  │ │ Provider │ │ Sandbox  │   │
│  │ Registry │ │ Manager  │ │ Router   │ │ (Docker) │   │
│  └──────────┘ └──────────┘ └──────────┘ └──────────┘   │
├─────────────────────────────────────────────────────────┤
│  MODEL LAYER (plug in, don't own)                       │
│  Claude Opus/Sonnet │ GPT-5.x │ Qwen │ DeepSeek │ HERO│
└─────────────────────────────────────────────────────────┘
```

## 6. Concrete first steps

1. Build observability (B20) first. You cannot optimize what you do not measure.
2. Add a Tree-sitter knowledge graph. It is the highest-return part: ~10x fewer tokens, 2.1x fewer tool calls in the Codebase-Memory study.
3. Add context pruning. Split lossless methods (caching, dedup) from lossy ones (compaction, trimming).
4. Add adaptive model routing. Do not send simple edits to a top-tier model.
5. Benchmark against real baselines. As of December 2026: Codex leads the tbench.ai agent board on price; Claude Code leads SWE-bench Pro.

## 7. Bottom line

Build an efficiency-first intelligence layer on top of a proven runtime.

The agent is dynamic because it:

- Understands the codebase structurally before edits (graph intelligence).
- Adapts reasoning effort to task difficulty (model routing).
- Remembers verified solutions (persistent memory).
- Prunes its own context (context engineering).
- Detects when it is stuck and changes strategy (loop detection).
- Measures everything (observability).
