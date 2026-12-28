use std::fs;

use agent_core::config;
use agent_core::types::AgentError;
use clap::Args;

use crate::cli::GlobalArgs;
use crate::output::Output;

const LONG_ABOUT: &str = "Create .agent/config.toml with defaults and comments.\n\n\
If the file exists, ask before overwrite unless --force is given. A backup is saved first.\n\n\
Examples:\n  \
agent config init\n  \
agent config init --force\n  \
agent config init --minimal";

#[derive(Debug, Args)]
#[command(long_about = LONG_ABOUT)]
pub struct InitArgs {
    /// Overwrite an existing config file without prompting.
    #[arg(long)]
    pub force: bool,

    /// Write only values that differ from defaults.
    #[arg(long)]
    pub minimal: bool,
}

pub fn execute(args: InitArgs, global: &GlobalArgs, output: &Output) -> Result<(), AgentError> {
    let root = &global.resolved_project_root;
    let path = root.join(config::DEFAULT_CONFIG_REL_PATH);

    let mut overwrite = args.force;
    if path.exists() && !args.force {
        let prompt = format!(
            "Config file {} already exists. Overwrite? [y/N]",
            path.display()
        );
        overwrite = output
            .confirm(&prompt, false)
            .map_err(|_| AgentError::Config {
                message: "config file exists; pass --force to overwrite in CI mode".into(),
                field: Some("config.toml".into()),
            })?;
        if !overwrite {
            output.line("agent: cancelled; existing config kept");
            return Ok(());
        }
    }

    if args.minimal {
        return init_minimal(root, overwrite, output);
    }

    let (written, models, ecosystems) =
        config::init_config_file(root, overwrite).map_err(|e| AgentError::Config {
            message: e.to_string(),
            field: Some("config.toml".into()),
        })?;
    output.line(&format!("agent: wrote {}", written.display()));
    if models.is_empty() {
        output.line("agent: Ollama not reachable; model tiers will auto-detect at startup");
    } else {
        output.line(&format!(
            "agent: detected Ollama models: {}",
            models.join(", ")
        ));
    }
    if !ecosystems.is_empty() {
        output.line(&format!(
            "agent: detected ecosystems: {}",
            ecosystems.join(", ")
        ));
    }
    // Sub-phase 2.2: append hardware-detected tier recommendations as
    // comments (best-effort; comment-only text keeps the file valid TOML,
    // and failures here never fail the init).
    let profile = session::ollama::hardware::detect_hardware();
    if let Some(block) = session::ollama::tiers::table::recommended_tier_comments(&profile) {
        use std::io::Write;
        let appended = fs::OpenOptions::new()
            .append(true)
            .open(&written)
            .and_then(|mut file| write!(file, "\n{block}"));
        if appended.is_ok() {
            output.line("agent: appended detected tier recommendations (commented) to config");
        }
    }
    // Sub-phase 2.7: pull-on-start status comment from the models
    // probed during init vs the hardware-recommended set (best-effort,
    // comment-only; failures never fail the init).
    {
        use std::io::Write;
        let recommended =
            session::ollama::pull::recommended_model_names(&profile, "nomic-embed-text");
        let missing: Vec<String> = recommended
            .iter()
            .filter(|name| {
                let wanted = session::ollama::normalize_config_name(name);
                !models
                    .iter()
                    .any(|m| session::ollama::normalize_config_name(m) == wanted)
            })
            .cloned()
            .collect();
        let block = session::ollama::pull::init_pull_comment(&models, &missing);
        let appended = fs::OpenOptions::new()
            .append(true)
            .open(&written)
            .and_then(|mut file| write!(file, "\n{block}"));
        if appended.is_ok() {
            output.line("agent: appended pull_on_start status comment to config");
        }
    }
    Ok(())
}

fn init_minimal(
    root: &std::path::Path,
    overwrite: bool,
    output: &Output,
) -> Result<(), AgentError> {
    let path = root.join(config::DEFAULT_CONFIG_REL_PATH);
    config::ensure_agent_dirs(root).map_err(|e| AgentError::Config {
        message: e.to_string(),
        field: None,
    })?;

    let current = if path.exists() && overwrite {
        let backup = root.join(".agent/config.toml.backup");
        fs::copy(&path, &backup).map_err(|e| AgentError::Io {
            message: e.to_string(),
            path: Some(backup),
        })?;
        fs::read_to_string(&path)
            .ok()
            .and_then(|text| config::parse_str(&text).ok())
            .unwrap_or_default()
    } else {
        config::Config::default()
    };

    let text = minimal_config_text(&current)?;
    fs::write(&path, &text).map_err(|e| AgentError::Io {
        message: e.to_string(),
        path: Some(path.clone()),
    })?;
    // Validate the file we just wrote.
    let parsed = config::parse_str(&text).map_err(|e| AgentError::Config {
        message: e.to_string(),
        field: Some("config.toml".into()),
    })?;
    let report =
        config::validate_with_env(&parsed, cfg!(feature = "browser"), config::axe_in_path());
    if !report.errors.is_empty() {
        return Err(AgentError::Validation {
            message: "generated minimal config is invalid".into(),
            findings: report.errors,
        });
    }
    config::ensure_gitignore(root).map_err(|e| AgentError::Config {
        message: e.to_string(),
        field: Some(".gitignore".into()),
    })?;
    output.line(&format!("agent: wrote minimal {}", path.display()));
    let models = config::probe_ollama_models(&parsed.ollama.host).unwrap_or_default();
    if models.is_empty() {
        output.line("agent: Ollama not reachable; model tiers will auto-detect at startup");
    } else {
        output.line(&format!(
            "agent: detected Ollama models: {}",
            models.join(", ")
        ));
    }
    let ecosystems = config::detect_ecosystems(root);
    if !ecosystems.is_empty() {
        output.line(&format!(
            "agent: detected ecosystems: {}",
            ecosystems.join(", ")
        ));
    }
    Ok(())
}

fn minimal_config_text(current: &config::Config) -> Result<String, AgentError> {
    let current_val = toml::Value::try_from(current).map_err(|e| AgentError::Internal {
        message: e.to_string(),
        context: Some("serialize current config".into()),
    })?;
    let default_val =
        toml::Value::try_from(config::Config::default()).map_err(|e| AgentError::Internal {
            message: e.to_string(),
            context: Some("serialize default config".into()),
        })?;

    let mut out = String::new();
    out.push_str("# Minimal agent config. Values that differ from defaults only.\n");
    if let (Some(cur_sections), Some(def_sections)) =
        (current_val.as_table(), default_val.as_table())
    {
        for (section, section_val) in cur_sections {
            let Some(def_table) = def_sections.get(section).and_then(|v| v.as_table()) else {
                continue;
            };
            let Some(table) = section_val.as_table() else {
                continue;
            };
            let changed: Vec<(&String, &toml::Value)> = table
                .iter()
                .filter(|(key, val)| def_table.get(*key) != Some(*val))
                .collect();
            if changed.is_empty() {
                continue;
            }
            out.push_str(&format!("\n[{section}]\n"));
            for (key, val) in changed {
                out.push_str(&format!("{key} = {}\n", format_toml_value(val)));
            }
        }
    }
    Ok(out)
}

fn format_toml_value(value: &toml::Value) -> String {
    match value {
        toml::Value::String(s) => serde_json::to_string(s).unwrap_or_else(|_| format!("\"{s}\"")),
        toml::Value::Integer(i) => i.to_string(),
        toml::Value::Float(f) => f.to_string(),
        toml::Value::Boolean(b) => b.to_string(),
        toml::Value::Array(items) => {
            let parts: Vec<String> = items.iter().map(format_toml_value).collect();
            format!("[{}]", parts.join(", "))
        }
        toml::Value::Datetime(d) => d.to_string(),
        toml::Value::Table(_) => "{}".to_string(),
    }
}
