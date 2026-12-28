use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct OllamaConfig {
    pub host: String,
    pub timeout_seconds: u64,
    pub tier1_model: Option<String>,
    pub tier2_model: Option<String>,
    pub tier3_model: Option<String>,
    pub reasoning_model: Option<String>,
    pub embedding_model: String,
    pub pull_on_start: bool,
    pub max_retries: u32,
    pub retry_base_delay_ms: u64,
    /// Sampling temperature for ORIENT/VERIFY calls (0.0-2.0).
    pub temperature_orient: f32,
    /// Sampling temperature for PLAN calls (0.0-2.0).
    pub temperature_plan: f32,
    /// Sampling temperature for EXECUTE calls (0.0-2.0).
    pub temperature_execute: f32,
}

impl Default for OllamaConfig {
    fn default() -> Self {
        Self {
            host: "http://localhost:11434".into(),
            timeout_seconds: 120,
            tier1_model: None,
            tier2_model: None,
            tier3_model: None,
            reasoning_model: None,
            embedding_model: "nomic-embed-text".into(),
            pull_on_start: false,
            max_retries: 3,
            retry_base_delay_ms: 1000,
            temperature_orient: 0.7,
            temperature_plan: 0.5,
            temperature_execute: 0.3,
        }
    }
}
