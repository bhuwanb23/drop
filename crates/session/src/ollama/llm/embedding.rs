//! Embedding calls (sub-phase 2.3): version-routed Ollama embedding API.
//! Ollama >= 0.3 batches via `/api/embed`; older versions answer one
//! `/api/embeddings` request per input. Local fastembed execution stays in
//! the knowledge crate: when the tier assignment selected fastembed (or
//! Ollama reports the model not loaded), this path warns on the log sink
//! and errors so the caller can fall back there.

use std::time::Duration;

use serde_json::{json, Value};
use uuid::Uuid;

use super::super::tiers::EmbeddingModelSelection;
use super::error::{classify_http_status, classify_reqwest_error, LLMError};
use super::request::estimate_tokens;
use super::retry::RetryDecision;
use super::LLMClient;

impl LLMClient {
    /// Embed a batch of inputs with the assigned Ollama embedding model.
    /// Prompt tokens are credited to the budget tracker. Not traced as a
    /// model call and not counted in `CallMetrics` (chat-only accounting).
    pub async fn call_embedding(&self, inputs: &[String]) -> Result<Vec<Vec<f32>>, LLMError> {
        if inputs.is_empty() {
            return Ok(Vec::new());
        }
        let model = match &self.embedding_selection {
            EmbeddingModelSelection::Ollama(name) => name.clone(),
            EmbeddingModelSelection::Fastembed => {
                let message = "embedding selection is fastembed (local); \
                    LLMClient::call_embedding is the Ollama path — \
                    use the knowledge crate embedder"
                    .to_string();
                log::warn!("{message}");
                self.send_log(&format!("Ollama: {message}"));
                return Err(LLMError::Internal { message });
            }
        };
        let request_id = Uuid::new_v4();
        let mut retry_count: u32 = 0;
        loop {
            match self.embed_once(inputs, &model).await {
                Ok((vectors, prompt_tokens)) => {
                    match self.budget.lock() {
                        Ok(mut budget) => {
                            budget.tokens_used = budget.tokens_used.saturating_add(prompt_tokens);
                        }
                        Err(poisoned) => {
                            let mut budget = poisoned.into_inner();
                            budget.tokens_used = budget.tokens_used.saturating_add(prompt_tokens);
                        }
                    }
                    return Ok(vectors);
                }
                Err(err) => {
                    if matches!(err, LLMError::ModelNotLoaded { .. }) {
                        let message = format!(
                            "Ollama: embedding model '{model}' is not loaded — \
                             caller should fall back to local fastembed"
                        );
                        log::warn!("{message}");
                        self.send_log(&message);
                        return Err(err);
                    }
                    match super::retry::retry_decision(
                        &err,
                        false,
                        retry_count,
                        self.config.max_retries,
                    ) {
                        RetryDecision::Retry => {
                            self.notify_retry(
                                &err,
                                retry_count + 1,
                                self.config.max_retries,
                                request_id,
                            )
                            .await;
                            retry_count += 1;
                        }
                        RetryDecision::Exhausted => {
                            return Err(LLMError::RetriesExhausted {
                                attempts: self.config.max_retries,
                                last_error: Box::new(err),
                            });
                        }
                        RetryDecision::Fatal => return Err(err),
                    }
                }
            }
        }
    }

    async fn embed_once(
        &self,
        inputs: &[String],
        model: &str,
    ) -> Result<(Vec<Vec<f32>>, u32), LLMError> {
        let timeout = Duration::from_secs(self.config.timeout_seconds);
        let (vectors, prompt_tokens) =
            if self.version >= (0, 3, 0) {
                let response = self
                    .post_json(
                        "/api/embed",
                        json!({"model": model, "input": inputs}),
                        timeout,
                        model,
                    )
                    .await?;
                let value: Value = response.json().await.map_err(|err| LLMError::Internal {
                    message: format!("failed to decode /api/embed response: {err}"),
                })?;
                let raw = value["embeddings"]
                    .as_array()
                    .ok_or_else(|| LLMError::Internal {
                        message: "/api/embed response has no embeddings array".to_string(),
                    })?;
                if raw.len() != inputs.len() {
                    return Err(LLMError::Internal {
                        message: format!(
                            "/api/embed returned {} vectors for {} inputs",
                            raw.len(),
                            inputs.len()
                        ),
                    });
                }
                let mut vectors = Vec::with_capacity(raw.len());
                for item in raw {
                    let vector: Vec<f32> =
                        serde_json::from_value(item.clone()).map_err(|err| LLMError::Internal {
                            message: format!("embedding vector is not a float array: {err}"),
                        })?;
                    vectors.push(vector);
                }
                let tokens = value["prompt_eval_count"]
                    .as_u64()
                    .map(|n| u32::try_from(n).unwrap_or(u32::MAX))
                    .unwrap_or_else(|| inputs.iter().map(|s| estimate_tokens(s)).sum());
                (vectors, tokens)
            } else {
                let mut vectors = Vec::with_capacity(inputs.len());
                let mut tokens: u32 = 0;
                for input in inputs {
                    let response = self
                        .post_json(
                            "/api/embeddings",
                            json!({"model": model, "prompt": input}),
                            timeout,
                            model,
                        )
                        .await?;
                    let value: Value = response.json().await.map_err(|err| LLMError::Internal {
                        message: format!("failed to decode /api/embeddings response: {err}"),
                    })?;
                    let vector: Vec<f32> = serde_json::from_value(value["embedding"].clone())
                        .map_err(|err| LLMError::Internal {
                            message: format!("embedding is not a float array: {err}"),
                        })?;
                    tokens = tokens.saturating_add(estimate_tokens(input));
                    vectors.push(vector);
                }
                (vectors, tokens)
            };
        if let Some(first) = vectors.first() {
            let expected = first.len();
            for vector in &vectors[1..] {
                if vector.len() != expected {
                    return Err(LLMError::EmbeddingDimensionMismatch {
                        expected: u32::try_from(expected).unwrap_or(u32::MAX),
                        actual: u32::try_from(vector.len()).unwrap_or(u32::MAX),
                    });
                }
            }
        }
        Ok((vectors, prompt_tokens))
    }

    async fn post_json(
        &self,
        path: &str,
        body: Value,
        timeout: Duration,
        model: &str,
    ) -> Result<reqwest::Response, LLMError> {
        let url = format!("{}{path}", self.host);
        match tokio::time::timeout(timeout, self.client.post(&url).json(&body).send()).await {
            Ok(Ok(response)) if response.status().is_success() => Ok(response),
            Ok(Ok(response)) => {
                let status = response.status().as_u16();
                let err_body = response.text().await.ok();
                Err(classify_http_status(status, err_body, model))
            }
            Ok(Err(err)) => Err(classify_reqwest_error(&err, self.config.timeout_seconds, 0)),
            Err(_elapsed) => Err(LLMError::Timeout {
                seconds: self.config.timeout_seconds,
                retry_count: 0,
            }),
        }
    }
}
