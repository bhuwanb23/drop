use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SecurityConfig {
    pub audit_ecosystems: Vec<String>,
    pub license_blocklist: Vec<String>,
    pub min_cvss_to_block: f32,
    pub vuln_cache_days: u32,
    /// CI-mode default for Tier-2 confirmation prompts: "deny" or "allow".
    pub ci_mode_tier2_default: String,
}

impl Default for SecurityConfig {
    fn default() -> Self {
        Self {
            audit_ecosystems: ["cargo", "pip", "npm", "yarn", "gem", "go"]
                .iter()
                .map(|s| s.to_string())
                .collect(),
            license_blocklist: ["AGPL-3.0", "AGPL-3.0-only", "AGPL-3.0-or-later", "SSPL-1.0"]
                .iter()
                .map(|s| s.to_string())
                .collect(),
            min_cvss_to_block: 7.0,
            vuln_cache_days: 7,
            ci_mode_tier2_default: "deny".to_string(),
        }
    }
}
