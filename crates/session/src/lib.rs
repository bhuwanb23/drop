//! Session orchestration for the agent harness.
//!
//! Sub-phase 2.1 adds the Ollama health check: [`ollama::check::run_health_check`]
//! probes `/api/version` + `/api/tags` and produces an immutable
//! [`OllamaState`] held for the session (consumed by model selection in 2.2).

pub mod embedding;
pub mod ollama;
pub mod pha;
pub mod structured_output;
pub mod toolcall;

pub use ollama::check::run_health_check;
pub use ollama::{OllamaCapability, OllamaFailureReason, OllamaModel, OllamaState};
