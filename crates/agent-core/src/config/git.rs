use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GitConfig {
    pub protected_branches: Vec<String>,
    pub require_conventional_commits: bool,
    pub max_pr_lines: u32,
    pub auto_create_feature_branch: bool,
    pub branch_prefix: String,
    pub inject_coauthor: bool,
    pub squash_before_pr: bool,
}

impl Default for GitConfig {
    fn default() -> Self {
        Self {
            protected_branches: ["main", "master", "production", "release"]
                .iter()
                .map(|s| s.to_string())
                .collect(),
            require_conventional_commits: true,
            max_pr_lines: 500,
            auto_create_feature_branch: true,
            branch_prefix: "agent/".into(),
            inject_coauthor: true,
            squash_before_pr: false,
        }
    }
}
