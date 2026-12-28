//! `LLMError`: the unified failure type for every LLMClient operation
//! (sub-phase 2.3), plus HTTP/transport classification and the
//! `AgentError` conversion used at component boundaries.

use std::fmt;

use agent_core::types::AgentError;

/// All ways a model call (or embedding call) can fail.
#[derive(Debug, Clone, PartialEq)]
pub enum LLMError {
    /// Ollama is not reachable (connection refused before any response).
    ConnectionRefused,
    /// Connection dropped mid-stream (after at least one chunk).
    ConnectionLost { retry_count: u32 },
    /// No bytes arrived within the between-chunk timeout window.
    Timeout { seconds: u64, retry_count: u32 },
    /// Ollama answered with a non-success HTTP status.
    Http {
        status_code: u16,
        body: Option<String>,
    },
    /// Estimated prompt exceeds the model's context window (pre-flight).
    ContextOverflow {
        tokens_estimated: u32,
        context_window: u32,
    },
    /// Ollama sent a line that is not valid JSON.
    MalformedStream { position: u64, raw_bytes: Vec<u8> },
    /// Stream ended with partial tool-call JSON that never completed.
    IncompleteToolCall { accumulated_fragments: String },
    /// Ollama reports the requested model is not pulled.
    ModelNotLoaded { model_name: String },
    /// All retries exhausted; `attempts` counts retries (tries = attempts+1).
    RetriesExhausted {
        attempts: u32,
        last_error: Box<LLMError>,
    },
    /// An embedding vector's dimension disagrees with the batch's first.
    EmbeddingDimensionMismatch { expected: u32, actual: u32 },
    /// Unexpected wrapper-internal failure (should never happen).
    Internal { message: String },
}

impl LLMError {
    /// Whether this failure kind is transient when it happens **before the
    /// first streamed chunk** (the producer's retry gate additionally
    /// requires that no tokens have been forwarded yet).
    pub fn retryable_pre_token(&self) -> bool {
        match self {
            Self::ConnectionRefused | Self::ConnectionLost { .. } | Self::Timeout { .. } => true,
            Self::Http { status_code, .. } => {
                *status_code == 429 || (500..=599).contains(status_code)
            }
            _ => false,
        }
    }

    /// HTTP status carried by this error, when applicable.
    pub fn http_status(&self) -> Option<u16> {
        match self {
            Self::Http { status_code, .. } => Some(*status_code),
            Self::ModelNotLoaded { .. } => Some(404),
            Self::RetriesExhausted { last_error, .. } => last_error.http_status(),
            _ => None,
        }
    }
}

/// Classify a non-success HTTP response. 404 means the model is not pulled;
/// everything else is carried as a generic Http error (retryability is
/// decided by `retryable_pre_token`).
pub fn classify_http_status(status: u16, body: Option<String>, model_name: &str) -> LLMError {
    if status == 404 {
        LLMError::ModelNotLoaded {
            model_name: model_name.to_string(),
        }
    } else {
        LLMError::Http {
            status_code: status,
            body,
        }
    }
}

/// Classify a reqwest transport failure. `retry_count` is stamped onto the
/// variants that carry it (the producer passes its current retry count).
pub fn classify_reqwest_error(
    err: &reqwest::Error,
    timeout_seconds: u64,
    retry_count: u32,
) -> LLMError {
    if err.is_timeout() {
        LLMError::Timeout {
            seconds: timeout_seconds,
            retry_count,
        }
    } else if err.is_connect() {
        LLMError::ConnectionRefused
    } else {
        LLMError::ConnectionLost { retry_count }
    }
}

impl fmt::Display for LLMError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ConnectionRefused => write!(f, "connection refused — Ollama is not reachable"),
            Self::ConnectionLost { retry_count } => {
                write!(f, "connection lost mid-stream (after {retry_count} retries)")
            }
            Self::Timeout {
                seconds,
                retry_count,
            } => write!(
                f,
                "no response for {seconds}s (after {retry_count} retries)"
            ),
            Self::Http { status_code, body } => match body {
                Some(body) => write!(f, "Ollama returned HTTP {status_code}: {body}"),
                None => write!(f, "Ollama returned HTTP {status_code}"),
            },
            Self::ContextOverflow {
                tokens_estimated,
                context_window,
            } => write!(
                f,
                "estimated prompt of {tokens_estimated} tokens exceeds context window {context_window}"
            ),
            Self::MalformedStream { position, .. } => {
                write!(f, "malformed JSON in stream at byte {position}")
            }
            Self::IncompleteToolCall {
                accumulated_fragments,
            } => write!(
                f,
                "stream ended with incomplete tool-call JSON ({} chars accumulated)",
                accumulated_fragments.len()
            ),
            Self::ModelNotLoaded { model_name } => {
                write!(f, "model '{model_name}' is not pulled in Ollama")
            }
            Self::RetriesExhausted { attempts, last_error } => {
                write!(f, "all {attempts} retries failed — last error: {last_error}")
            }
            Self::EmbeddingDimensionMismatch { expected, actual } => {
                write!(f, "embedding dimension mismatch: expected {expected}, got {actual}")
            }
            Self::Internal { message } => write!(f, "internal LLM client error: {message}"),
        }
    }
}

impl std::error::Error for LLMError {}

impl From<LLMError> for AgentError {
    fn from(err: LLMError) -> Self {
        let message = err.to_string();
        match err {
            LLMError::ContextOverflow { .. } => AgentError::Tool {
                tool_name: "model_call".to_string(),
                stage: 0,
                message,
            },
            LLMError::ModelNotLoaded { model_name } => AgentError::Ollama {
                message,
                model: Some(model_name),
                status_code: Some(404),
            },
            LLMError::Http { status_code, .. } => AgentError::Ollama {
                message,
                model: None,
                status_code: Some(status_code),
            },
            _ => AgentError::Ollama {
                message,
                model: None,
                status_code: None,
            },
        }
    }
}
