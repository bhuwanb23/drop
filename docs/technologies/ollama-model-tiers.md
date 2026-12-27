# Ollama Model Tier System

Source: response 21, Part 2 and Part 4. Model scores and hardware numbers are source estimates. No measurements were made here.

## Why Ollama first

- No API cost, no rate limits, no data leaves the machine.
- Serves D02: money not spent on API calls can pay for more compute.
- `ollama-rs` gives streaming, tool calling, structured JSON, and embeddings.
- Streaming tool calls work since Ollama v0.4 (May 2025). The agent sees tool-call intent as tokens arrive, not after a full blocking reply. This feeds the 7-stage tool pipeline.

## Agent tiers

| Agent tier | Role | Notes |
| --- | --- | --- |
| Tier-1 (fast) | ORIENT, VERIFY | Small model, low cost |
| Tier-2 (balanced) | PLAN | Mid model |
| Tier-3 (quality) | EXECUTE | Largest model that fits |

The selected model for each tier depends on VRAM.

## VRAM tier 1 — 8 GB (entry: RTX 3060/4060, MacBook 8 GB)

| Agent tier | Model | VRAM | Context |
| --- | --- | --- | --- |
| Tier-1 | `qwen2.5-coder:1.5b` | 1.0 GB | 32K |
| Tier-2 | `qwen2.5-coder:3b` | 1.9 GB | 32K |
| Tier-3 | `qwen2.5-coder:7b` | 4.7 GB | 128K |

Source claim: `qwen2.5-coder:7b` scores 80.1% on HumanEval. Default pick on 8 GB is `qwen2.5-coder:3b`.

## VRAM tier 2 — 16 GB (RTX 3070/4070, MacBook Pro M3)

| Agent tier | Model | VRAM | Context |
| --- | --- | --- | --- |
| Tier-1 | `qwen2.5-coder:3b` | 1.9 GB | 32K |
| Tier-2 | `qwen2.5-coder:7b` | 4.7 GB | 128K |
| Tier-3 | `qwen2.5-coder:14b` | 9.0 GB | 32K |

## VRAM tier 3 — 24 GB+ (RTX 3090/4090, Mac Studio M4)

| Agent tier | Model | VRAM | Context |
| --- | --- | --- | --- |
| Tier-1 | `qwen2.5-coder:7b` | 4.7 GB | 128K |
| Tier-2 | `qwen2.5-coder:14b` | 9.0 GB | 32K |
| Tier-3 | `qwen2.5-coder:32b` | 20 GB | 128K |

Default for serious local coding: `qwen2.5-coder:32b-instruct-q4_K_M`. Source claims 73.7 on Aider benchmark, 128K context, 92 languages.

## VRAM tier 4 — 48 GB+ (dual 3090, A6000, Mac Studio M4 Max 128 GB)

| Agent tier | Model | VRAM | Context |
| --- | --- | --- | --- |
| Tier-1 | `qwen2.5-coder:7b` | 4.7 GB | 128K |
| Tier-2 | `qwen2.5-coder:32b` | 20 GB | 128K |
| Tier-3 | `qwen3-coder:30b` or `deepseek-r1:32b` | 19–20 GB | 256K |

Source claim: for autonomous coding agents, the local floor in 2026 is Qwen2.5-Coder-32B at Q4 or DeepSeek-Coder-V2.5 at AWQ-INT4 on a 24 GB card.

## Reasoning models

For HIGH-complexity edits (entity fanout of 5+ communities, circular dependency resolution, algorithm design), the PAMR router can escalate Tier-3:

| Use case | Model | VRAM |
| --- | --- | --- |
| Complex debugging | `deepseek-r1:14b` | 9 GB |
| Algorithm design | `deepseek-r1:32b` | 20 GB |
| Maximum reasoning | `deepseek-r1:70b` | 48 GB+ |

## Startup probe

1. Call `GET http://localhost:11434/api/tags` to list pulled models.
2. For each tier (1 to 4), pick the best available model from the tier table.
3. If a tier has no suitable model, use the next-lower tier model.
4. If Ollama is unreachable, hard stop with setup steps.
5. Log the selected model per tier in `.agent/agent.db`.

The user can pin models in `.agent/config.toml`.

## Embedding model

Use Ollama for embeddings too:

```
Model:    nomic-embed-text
Dims:     768
Context:  8192 tokens
Size:     ~270 MB
Latency:  ~20 ms per document on CPU (source estimate)
```

This replaces `fastembed` as the main path. `fastembed` stays as a fallback when `nomic-embed-text` is not pulled.

## Related files

- `technologies/rust-ollama-stack.md` — full stack.
- `solutions/10-model-routing-economics/` — routing design (PAMR, CGL).
