use std::fs;

use agent_core::config;
use agent_core::types::AgentError;
use clap::Args;

use crate::cli::GlobalArgs;
use crate::output::Output;

const SECTIONS: [&str; 9] = [
    "ollama",
    "budget",
    "phases",
    "knowledge",
    "git",
    "verification",
    "tools",
    "security",
    "mcp",
];

const LONG_ABOUT: &str = "Show the fully resolved config with value sources.\n\n\
Examples:\n  \
agent config show\n  \
agent config show --json\n  \
agent config show --section ollama";

#[derive(Debug, Args)]
#[command(long_about = LONG_ABOUT)]
pub struct ShowArgs {
    /// Output JSON instead of TOML.
    #[arg(long)]
    pub json: bool,

    /// Show only one section (ollama, budget, phases, knowledge, git, verification, tools, security, mcp).
    #[arg(long, value_name = "SECTION")]
    pub section: Option<String>,
}

pub fn execute(args: ShowArgs, global: &GlobalArgs, output: &Output) -> Result<(), AgentError> {
    let root = &global.resolved_project_root;
    let loaded = config::load_project(root, cfg!(feature = "browser"), config::axe_in_path())
        .map_err(|e| AgentError::Config {
            message: e.to_string(),
            field: None,
        })?;
    for warning in &loaded.warnings {
        output.warn(warning);
    }

    let section = match &args.section {
        Some(name) => {
            if !SECTIONS.contains(&name.as_str()) {
                return Err(AgentError::Config {
                    message: format!(
                        "unknown section '{name}'; valid sections: {}",
                        SECTIONS.join(", ")
                    ),
                    field: Some("section".into()),
                });
            }
            Some(name.as_str())
        }
        None => None,
    };

    if args.json {
        let value = serde_json::to_value(&loaded.config).map_err(|e| AgentError::Internal {
            message: e.to_string(),
            context: Some("config show json".into()),
        })?;
        let value = match section {
            Some(name) => value.get(name).cloned().unwrap_or(serde_json::Value::Null),
            None => value,
        };
        println!(
            "{}",
            serde_json::to_string_pretty(&value).map_err(|e| AgentError::Internal {
                message: e.to_string(),
                context: Some("config show json".into()),
            })?
        );
        return Ok(());
    }

    let toml_text = toml::to_string(&loaded.config).map_err(|e| AgentError::Internal {
        message: e.to_string(),
        context: Some("serialize resolved config".into()),
    })?;

    let config_path = root.join(config::DEFAULT_CONFIG_REL_PATH);
    let file_raw: Option<toml::Value> = fs::read_to_string(&config_path)
        .ok()
        .and_then(|text| toml::from_str(&text).ok());

    let annotated = annotate(&toml_text, file_raw.as_ref());
    let body = match section {
        Some(name) => filter_section(&annotated, name),
        None => annotated,
    };
    print!("{body}");
    Ok(())
}

fn annotate(toml_text: &str, file_raw: Option<&toml::Value>) -> String {
    let mut out = String::new();
    let mut current = String::new();
    for line in toml_text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            out.push('\n');
            continue;
        }
        if trimmed.starts_with('[') && trimmed.ends_with(']') && !trimmed.starts_with("[[") {
            current = trimmed[1..trimmed.len() - 1].trim().to_string();
            out.push_str(line);
            out.push('\n');
            continue;
        }
        if let Some(eq) = line.find('=') {
            let key = line[..eq].trim();
            if !key.is_empty() && !key.contains(char::is_whitespace) {
                let env_name = format!(
                    "AGENT_{}_{}",
                    current.to_uppercase(),
                    key.to_uppercase().replace('.', "_")
                );
                let source = if std::env::var(&env_name).is_ok() {
                    format!("environment variable {env_name}")
                } else if file_has_key(file_raw, &current, key) {
                    "config file".to_string()
                } else {
                    "default".to_string()
                };
                out.push_str(&format!("{line}  # source: {source}\n"));
                continue;
            }
        }
        out.push_str(line);
        out.push('\n');
    }
    out
}

fn file_has_key(file_raw: Option<&toml::Value>, section: &str, key: &str) -> bool {
    file_raw
        .and_then(|v| v.get(section))
        .and_then(|v| v.as_table())
        .map(|t| t.contains_key(key))
        .unwrap_or(false)
}

fn filter_section(annotated: &str, section: &str) -> String {
    let header = format!("[{section}]");
    let mut out = String::new();
    let mut inside = false;
    for line in annotated.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') && trimmed.ends_with(']') && !trimmed.starts_with("[[") {
            inside = trimmed == header;
            if inside {
                out.push_str(line);
                out.push('\n');
            }
            continue;
        }
        if inside {
            out.push_str(line);
            out.push('\n');
        }
    }
    out
}
