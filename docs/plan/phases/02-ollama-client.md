# Phase 2 — Ollama Client and Model Management

Goal: the agent can talk to Ollama. Model auto-detection, tier choice, streaming, and tool calling all work.

| Sub-phase | What gets built |
| --- | --- |
| 2.1 | Ollama health check: `GET /api/version` + `/api/tags` at startup, typed `OllamaState` + capability assessment, missing-required detection (streaming pull in 2.7), fail fast with a clear message if Ollama is down, `OLLAMA_HEALTH_CHECK` trace event (schema v14), rebuilt `config check-ollama` — **Done** ([record](../subphases/02-ollama-client/2.1-ollama-health-check.md)) |
| 2.2 | Model tier auto-detection: parallel hardware probes (NVIDIA/Apple Silicon/AMD/CPU RAM), tier table + preference matching with size fallback, hard-error config overrides, VRAM validation, `TierAssignment` trace (schema v15), `config init` recommendation comments — **Done** ([record](../subphases/02-ollama-client/2.2-model-tier-detection.md)) |
| 2.3 | `LLMClient` async (tokio) wrapper: phase-routed streaming `/api/chat` with NDJSON assembly, tool-call reassembly, pre-first-token retries with truncated exponential backoff+jitter, ContextOverflow pre-check, token accounting (BudgetTracker + metrics), `MODEL_CALL_STARTED/COMPLETED` traces (schema v16), version-routed `call_embedding` — **Done** ([record](../subphases/02-ollama-client/2.3-llmclient-wrapper.md)) |
| 2.4 | Tool calling: `Tool` trait + 16 stub tools, session dispatcher (phase scope, arg validation, trace, cache/gate/policy seams), result injector, multi-tool round manager — **Done** ([record](../subphases/02-ollama-client/2.4-tool-calling.md)) |
| 2.5 | Structured output: schemars-derived `ValidatedEditPlan` schema + Ollama `format` enforcement, 5-check post-hoc validation with auto-corrections, correction protocol (regression + partial recovery), extraction fallback, schema-version tracking (DB v17) — **Done** ([record](../subphases/02-ollama-client/2.5-structured-output.md)) |
| 2.6 | Embedding client: `nomic-embed-text` via Ollama, batch requests, cache in `entity_embeddings` |
| 2.7 | Pull on start: if set in config and the model is missing, call `POST /api/pull` and show progress in the TUI |

## Phase 2 gate

- `agent run "hello"` reaches Ollama, gets a streamed reply, and shows it in the TUI.
- Tool calls go out and come back with correct results.
- The model tier is detected and logged in the session record.

## Related files

- `../README.md` — plan overview.
- `../../technologies/ollama-model-tiers.md` — tier table and startup probe.
- `../../spec/config.md` — Ollama config fields.
