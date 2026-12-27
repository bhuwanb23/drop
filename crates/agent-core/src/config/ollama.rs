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
        }
    }
}
