//! Chat-request construction (sub-phase 2.3): phase routing, temperature
//! resolution, tool-schema caching, token estimation, and the
//! context-overflow pre-check. Pure functions of `(client config, request)`
//! except for the tool-schema cache.

use serde_json::{json, Value};

use super::error::LLMError;
use super::types::ModelRequest;
use super::LLMClient;

/// Rough token estimate: `ceil(chars / 3)`. Deliberately conservative —
/// used only for the overflow pre-flight and for estimated counts when
/// Ollama omits them (never for billing-grade accounting).
pub(crate) fn estimate_tokens(text: &str) -> u32 {
    let chars = text.chars().count();
    u32::try_from(chars.div_ceil(3)).unwrap_or(u32::MAX)
}

/// Total estimated prompt tokens (message contents only).
pub(crate) fn estimate_request_tokens(request: &ModelRequest) -> u32 {
    request
        .messages
        .iter()
        .map(|message| estimate_tokens(&message.content))
        .sum()
}

impl LLMClient {
    /// Sampling temperature for a request: explicit override wins, then the
    /// per-phase config value (VERIFY shares the ORIENT setting).
    pub(crate) fn resolve_temperature(&self, request: &ModelRequest) -> f32 {
        if let Some(temperature) = request.temperature {
            return temperature;
        }
        match request.phase {
            agent_core::types::Phase::Orient | agent_core::types::Phase::Verify => {
                self.config.temperature_orient
            }
            agent_core::types::Phase::Plan => self.config.temperature_plan,
            agent_core::types::Phase::Execute => self.config.temperature_execute,
        }
    }

    /// Context window governing the overflow pre-check: the request's own
    /// override, else the tier window recorded at assignment time.
    pub(crate) fn resolve_context_window(&self, request: &ModelRequest) -> Option<u32> {
        request
            .context_window
            .or_else(|| self.context_windows.get(&request.phase).copied())
    }

    /// Tool schemas in wire format, cached per `(phase, tool names)` so a
    /// stable tool set serializes once. NOTE: `prefer_reasoning` is not part
    /// of the key — schemas do not depend on the routed model.
    pub(crate) fn tool_schemas(&self, request: &ModelRequest) -> Vec<Value> {
        let names: Vec<&str> = request
            .tools
            .iter()
            .map(|tool| tool.name.as_str())
            .collect();
        let key = format!("{:?}:{}", request.phase, names.join(","));
        if let Ok(cache) = self.tool_cache.lock() {
            if let Some(cached) = cache.get(&key) {
                return cached.clone();
            }
        }
        let built: Vec<Value> = request.tools.iter().map(|tool| tool.to_json()).collect();
        if let Ok(mut cache) = self.tool_cache.lock() {
            cache.insert(key, built.clone());
        }
        built
    }

    /// Build the `/api/chat` JSON body for a streaming call.
    pub(crate) fn build_chat_request(&self, request: &ModelRequest) -> Value {
        let model = self.model_for(request.phase, request.prefer_reasoning);
        let messages: Vec<Value> = request.messages.iter().map(|m| m.to_json()).collect();
        let mut options = json!({
            "temperature": self.resolve_temperature(request),
        });
        if let Some(window) = self.resolve_context_window(request) {
            options["num_ctx"] = json!(window);
        }
        if let Some(max_tokens) = request.max_tokens {
            options["num_predict"] = json!(max_tokens);
        }
        let mut body = json!({
            "model": model,
            "messages": messages,
            "stream": true,
            "options": options,
        });
        if !request.tools.is_empty() {
            body["tools"] = json!(self.tool_schemas(request));
        }
        if let Some(format) = &request.format {
            body["format"] = format.clone();
        }
        body
    }

    /// Pre-flight overflow check. Runs inside the producer task so the
    /// Started/Completed trace pair still brackets pre-flight failures.
    pub(crate) fn check_context_overflow(&self, request: &ModelRequest) -> Result<(), LLMError> {
        if let Some(window) = self.resolve_context_window(request) {
            let estimated = estimate_request_tokens(request);
            if estimated > window {
                return Err(LLMError::ContextOverflow {
                    tokens_estimated: estimated,
                    context_window: window,
                });
            }
        }
        Ok(())
    }
}
