use std::fmt;
use std::path::PathBuf;

/// Errors from loading, parsing, or validating config.
#[derive(Debug)]
pub enum ConfigError {
    Io(String),
    Parse(String),
    Env(String),
    Invalid(Vec<String>),
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ConfigError::Io(m) => write!(f, "config file error: {m}"),
            ConfigError::Parse(m) => write!(f, "config parse error: {m}"),
            ConfigError::Env(m) => write!(f, "config environment error: {m}"),
            ConfigError::Invalid(errors) => {
                write!(f, "invalid config:")?;
                for e in errors {
                    write!(f, "\n  - {e}")?;
                }
                Ok(())
            }
        }
    }
}

impl std::error::Error for ConfigError {}

/// Validation output: errors block startup; warnings and infos do not.
#[derive(Debug, Default)]
pub struct ValidationReport {
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
    pub infos: Vec<String>,
}

/// Result of loading config for a project.
#[derive(Debug)]
pub struct LoadedConfig {
    pub config: super::Config,
    pub config_path: Option<PathBuf>,
    pub warnings: Vec<String>,
    pub infos: Vec<String>,
}
