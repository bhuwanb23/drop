use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ToolsConfig {
    pub browser_enabled: bool,
    pub browser_path: Option<String>,
    pub storybook_url: Option<String>,
    pub accessibility_check: bool,
    pub concurrency_analysis: bool,
    pub supply_chain_audit: bool,
}

impl Default for ToolsConfig {
    fn default() -> Self {
        Self {
            browser_enabled: false,
            browser_path: None,
            storybook_url: None,
            accessibility_check: false,
            concurrency_analysis: true,
            supply_chain_audit: true,
        }
    }
}
