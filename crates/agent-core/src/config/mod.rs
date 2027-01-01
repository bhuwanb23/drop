//! Config system for `.agent/config.toml`.
//!
//! Layered resolution: code defaults, then config file, then environment
//! variables (`AGENT_<SECTION>_<FIELD>`). Validation is separate from parsing.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

mod budget;
mod env;
mod env_macros;
mod env_more;
mod error;
mod git;
mod gitignore;
mod init;
mod init_render;
mod knowledge;
mod mcp;
mod ollama;
mod phases;
mod security;
#[cfg(test)]
mod tests;
mod tools;
mod validate;
mod verification;

pub use budget::BudgetConfig;
pub use env::apply_env;
pub use error::{ConfigError, LoadedConfig, ValidationReport};
pub use git::GitConfig;
pub use gitignore::{ensure_gitignore, GITIGNORE_ENTRIES};
pub use init::{detect_ecosystems, init_config_file, probe_ollama_models};
pub use init_render::render_default_config;
pub use knowledge::KnowledgeConfig;
pub use mcp::{McpConfig, McpTransport};
pub use ollama::OllamaConfig;
pub use phases::PhasesConfig;
pub use security::SecurityConfig;
pub use tools::ToolsConfig;
pub use validate::{axe_in_path, validate, validate_with_env};
pub use verification::VerificationConfig;

pub const DEFAULT_CONFIG_REL_PATH: &str = ".agent/config.toml";
/// Relative path of the legacy per-project fastembed/ONNX model
/// cache. Production paths now use [`shared_model_cache_dir`]
/// (one copy per user); this constant remains for tests/tools
/// that seed or inspect a project-local cache.
pub const MODELS_REL_PATH: &str = ".agent/models";

/// Shared fastembed/ONNX model cache dir — one copy per user,
/// not one per project (the model is identical everywhere).
/// Precedence: `AGENT_MODEL_CACHE_DIR` env override, then the
/// platform cache dir (`%LOCALAPPDATA%\agent\models` on Windows,
/// `~/Library/Caches/agent/models` on macOS,
/// `$XDG_CACHE_HOME/agent/models` or `~/.cache/agent/models` on
/// Linux), then `~/.agent/models`, then the relative legacy path.
pub fn shared_model_cache_dir() -> std::path::PathBuf {
    use std::path::PathBuf;
    if let Ok(dir) = std::env::var("AGENT_MODEL_CACHE_DIR") {
        let dir = dir.trim();
        if !dir.is_empty() {
            return PathBuf::from(dir);
        }
    }
    #[cfg(windows)]
    if let Ok(base) = std::env::var("LOCALAPPDATA") {
        if !base.is_empty() {
            return PathBuf::from(base).join("agent").join("models");
        }
    }
    #[cfg(target_os = "macos")]
    if let Ok(home) = std::env::var("HOME") {
        if !home.is_empty() {
            return PathBuf::from(home)
                .join("Library")
                .join("Caches")
                .join("agent")
                .join("models");
        }
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    if let Ok(xdg) = std::env::var("XDG_CACHE_HOME") {
        if !xdg.is_empty() {
            return PathBuf::from(xdg).join("agent").join("models");
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        return PathBuf::from(home).join(".agent").join("models");
    }
    PathBuf::from(MODELS_REL_PATH)
}
/// Relative path of the tantivy BM25 search index.
pub const SEARCH_INDEX_REL_PATH: &str = ".agent/search_index";

/// Root config: one field per TOML section.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub ollama: OllamaConfig,
    pub budget: BudgetConfig,
    pub phases: PhasesConfig,
    pub knowledge: KnowledgeConfig,
    pub git: GitConfig,
    pub verification: VerificationConfig,
    pub tools: ToolsConfig,
    pub security: SecurityConfig,
    pub mcp: McpConfig,
}

/// Walk up from `start` until a folder with `.git` is found.
pub fn find_project_root(start: &Path) -> Option<PathBuf> {
    let mut cur = start;
    loop {
        if cur.join(".git").exists() {
            return Some(cur.to_path_buf());
        }
        cur = cur.parent()?;
    }
}

/// Create the `.agent/` folders used across phases.
pub fn ensure_agent_dirs(root: &Path) -> Result<PathBuf, ConfigError> {
    let agent_dir = root.join(".agent");
    for sub in ["", "scratchpad", "models", "checkpoints", "search_index"] {
        let dir = if sub.is_empty() {
            agent_dir.clone()
        } else {
            agent_dir.join(sub)
        };
        fs::create_dir_all(&dir).map_err(|e| ConfigError::Io(format!("{}: {e}", dir.display())))?;
    }
    Ok(agent_dir)
}

/// Load config for `project_root`: defaults, file, env, then validate.
///
/// `browser_compiled` tells the validator whether the binary has the browser
/// feature. `axe_available` tells it whether `axe-cli` is in PATH.
pub fn load_project(
    project_root: &Path,
    browser_compiled: bool,
    axe_available: bool,
) -> Result<LoadedConfig, ConfigError> {
    ensure_agent_dirs(project_root)?;
    let path = project_root.join(DEFAULT_CONFIG_REL_PATH);
    log::debug!("Loading config from: {}", path.display());

    let mut config = if path.exists() {
        let text = fs::read_to_string(&path)
            .map_err(|e| ConfigError::Io(format!("{}: {e}", path.display())))?;
        parse_str(&text)?
    } else {
        Config::default()
    };

    apply_env(&mut config, &|section, key| {
        let name = format!("AGENT_{}_{}", section.to_uppercase(), key.to_uppercase());
        std::env::var(name).ok()
    })?;

    normalize(&mut config);
    let report = validate_with_env(&config, browser_compiled, axe_available);
    if !report.errors.is_empty() {
        return Err(ConfigError::Invalid(report.errors));
    }

    let mut infos = report.infos;
    let config_path = if path.exists() {
        Some(path)
    } else {
        infos.push("no config file found; using code defaults".into());
        None
    };

    Ok(LoadedConfig {
        config,
        config_path,
        warnings: report.warnings,
        infos,
    })
}

/// Parse a TOML string into a `Config` (defaults fill absent sections/fields).
pub fn parse_str(text: &str) -> Result<Config, ConfigError> {
    let mut config: Config = toml::from_str(text).map_err(|e| ConfigError::Parse(e.to_string()))?;
    normalize(&mut config);
    Ok(config)
}

fn normalize(config: &mut Config) {
    while config.ollama.host.ends_with('/') && !config.ollama.host.is_empty() {
        config.ollama.host.pop();
    }
}
