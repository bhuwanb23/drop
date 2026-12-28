use std::fs;

use agent_core::config;
use agent_core::types::AgentError;
use clap::{Args, Subcommand};

use super::{config_init, config_ollama, config_show};
use crate::cli::GlobalArgs;
use crate::output::{Color, Output};

const LONG_ABOUT: &str = "Initialize, validate, and inspect configuration.\n\n\
Examples:\n  \
agent config init --force\n  \
agent config validate\n  \
agent config show --section ollama";

#[derive(Debug, Args)]
#[command(long_about = LONG_ABOUT)]
pub struct ConfigArgs {
    #[command(subcommand)]
    pub command: ConfigCommand,
}

#[derive(Debug, Subcommand)]
pub enum ConfigCommand {
    /// Create .agent/config.toml with defaults and comments.
    Init(config_init::InitArgs),
    /// Load config, run validation, and report errors and warnings.
    Validate(ValidateArgs),
    /// Show the resolved config after defaults, file, and env.
    Show(config_show::ShowArgs),
    /// Probe Ollama and list available models.
    CheckOllama(CheckOllamaArgs),
}

#[derive(Debug, Args)]
pub struct CheckOllamaArgs {
    /// Output the health check as JSON (serialized OllamaState).
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct ValidateArgs {
    /// Output a JSON report: {"valid": bool, "errors": [...], "warnings": [...]}.
    #[arg(long)]
    pub json: bool,
}

pub fn execute(args: ConfigArgs, global: GlobalArgs) -> Result<(), AgentError> {
    let output = Output::from_global(&global);
    match args.command {
        ConfigCommand::Init(init) => config_init::execute(init, &global, &output),
        ConfigCommand::Validate(validate_args) => validate(&global, &output, validate_args.json),
        ConfigCommand::Show(show) => config_show::execute(show, &global, &output),
        ConfigCommand::CheckOllama(check) => config_ollama::execute(&global, &output, check.json),
    }
}

fn validate(global: &GlobalArgs, output: &Output, json: bool) -> Result<(), AgentError> {
    let root = &global.resolved_project_root;
    let path = root.join(config::DEFAULT_CONFIG_REL_PATH);
    let mut errors: Vec<String> = Vec::new();
    let mut warnings: Vec<String> = Vec::new();

    if path.exists() {
        match fs::read_to_string(&path) {
            Ok(text) => match config::parse_str(&text) {
                Ok(mut cfg) => {
                    let lookup = |section: &str, key: &str| {
                        std::env::var(format!(
                            "AGENT_{}_{}",
                            section.to_uppercase(),
                            key.to_uppercase()
                        ))
                        .ok()
                    };
                    match config::apply_env(&mut cfg, &lookup) {
                        Ok(()) => {
                            let report = config::validate_with_env(
                                &cfg,
                                cfg!(feature = "browser"),
                                config::axe_in_path(),
                            );
                            errors.extend(report.errors);
                            warnings.extend(report.warnings);
                        }
                        Err(e) => errors.push(e.to_string()),
                    }
                }
                Err(e) => errors.push(e.to_string()),
            },
            Err(e) => errors.push(format!("cannot read {}: {e}", path.display())),
        }
    } else {
        let report = config::validate_with_env(
            &config::Config::default(),
            cfg!(feature = "browser"),
            config::axe_in_path(),
        );
        warnings.extend(report.warnings);
    }

    let valid = errors.is_empty();
    if json || output.ci {
        let json = serde_json::json!({
            "valid": valid,
            "errors": errors,
            "warnings": warnings,
        });
        println!(
            "{}",
            serde_json::to_string_pretty(&json).map_err(|e| AgentError::Internal {
                message: e.to_string(),
                context: Some("config validate json".into()),
            })?
        );
    } else {
        for warning in &warnings {
            output.warn(warning);
        }
        if valid {
            let line = if warnings.is_empty() {
                "✓ Configuration is valid".to_string()
            } else {
                format!("✓ Configuration is valid ({} warning(s))", warnings.len())
            };
            output.line(&output.paint(&line, Color::Green));
        } else {
            output.line(&output.paint("✗ Configuration is invalid:", Color::Red));
            for error in &errors {
                output.line(&output.paint(&format!("  - {error}"), Color::Red));
            }
        }
    }

    if valid {
        Ok(())
    } else {
        Err(AgentError::Config {
            message: "configuration is invalid".into(),
            field: None,
        })
    }
}
