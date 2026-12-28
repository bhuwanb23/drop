use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct KnowledgeConfig {
    pub embedding_dimensions: u32,
    pub embedding_batch_size: u32,
    pub bm25_weight: f32,
    pub rrf_k: u32,
    pub community_coherence_bonus: bool,
    pub community_resolution: f32,
    pub search_result_limit: u32,
    pub gcd_signature_max_tokens: u32,
    pub gcd_body_max_tokens: u32,
    pub gcd_file_max_tokens: u32,
    pub tool_results_slot_tokens: u32,
    pub read_cache_max_memory_mb: u32,
    pub watch_debounce_ms: u32,
    pub dfpep_within_community_depth: u32,
    pub dfpep_across_community_depth: u32,
    pub dfpep_hub_threshold: u32,
    pub reindex_on_change: bool,
    pub community_detection_min_size: u32,
    pub index_languages: Vec<String>,
}

impl Default for KnowledgeConfig {
    fn default() -> Self {
        Self {
            embedding_dimensions: 768,
            embedding_batch_size: 32,
            bm25_weight: 0.6,
            rrf_k: 60,
            community_coherence_bonus: true,
            community_resolution: 1.0,
            search_result_limit: 10,
            gcd_signature_max_tokens: 50,
            gcd_body_max_tokens: 500,
            gcd_file_max_tokens: 5000,
            tool_results_slot_tokens: 2000,
            read_cache_max_memory_mb: 50,
            watch_debounce_ms: 500,
            dfpep_within_community_depth: 5,
            dfpep_across_community_depth: 2,
            dfpep_hub_threshold: 10,
            reindex_on_change: true,
            community_detection_min_size: 3,
            index_languages: [
                "rust",
                "python",
                "typescript",
                "javascript",
                "go",
                "java",
                "c",
                "cpp",
                "ruby",
            ]
            .iter()
            .map(|s| s.to_string())
            .collect(),
        }
    }
}
