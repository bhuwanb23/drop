use std::time::Duration;

use agent_core::config;
use agent_core::types::AgentError;
use serde_json::Value;

use crate::cli::GlobalArgs;
use crate::output::{Color, Output};

pub fn execute(global: &GlobalArgs, output: &Output) -> Result<(), AgentError> {
    let root = &global.resolved_project_root;
    let loaded = config::load_project(root, cfg!(feature = "browser"), config::axe_in_path())
        .map_err(|e| AgentError::Config {
            message: e.to_string(),
            field: None,
        })?;
    for warning in &loaded.warnings {
        output.warn(warning);
    }

    let ollama = &loaded.config.ollama;
    let host = ollama.host.clone();
    let url = format!("{host}/api/tags");
    output.debug(&format!("GET {url}"));

    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(ollama.timeout_seconds.max(1)))
        .build()
        .map_err(|e| AgentError::Ollama {
            message: e.to_string(),
            model: None,
            status_code: None,
        })?;

    let response = client.get(&url).send().map_err(|e| {
        let detail = if e.is_timeout() {
            format!(
                "timed out after {}s; check ollama.host ({host})",
                ollama.timeout_seconds
            )
        } else if e.is_connect() {
            format!("connection refused at {host}; is Ollama running? Start it with: ollama serve")
        } else {
            format!("{e}; check ollama.host ({host})")
        };
        AgentError::Ollama {
            message: detail,
            model: None,
            status_code: None,
        }
    })?;

    let status = response.status();
    if !status.is_success() {
        return Err(AgentError::Ollama {
            message: format!("GET {url} returned HTTP {status}"),
            model: None,
            status_code: Some(status.as_u16()),
        });
    }

    let body: Value = response.json().map_err(|e| AgentError::Ollama {
        message: format!("invalid JSON from {url}: {e}"),
        model: None,
        status_code: Some(status.as_u16()),
    })?;

    let models: Vec<(String, u64)> = body
        .get("models")
        .and_then(|m| m.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|m| {
                    let name = m.get("name")?.as_str()?.to_string();
                    let size = m.get("size").and_then(|s| s.as_u64()).unwrap_or(0);
                    Some((name, size))
                })
                .collect()
        })
        .unwrap_or_default();

    output.line(&format!(
        "Ollama server: {host} {} (responding)",
        output.paint("✓", Color::Green)
    ));
    if models.is_empty() {
        output.line("No models installed. Pull one with: ollama pull qwen2.5-coder:7b");
        return Ok(());
    }

    let recommended = recommend(&models, &ollama.embedding_model);
    output.line("");
    output.line("Available models:");
    for (name, size) in &models {
        let role = role_for(name, *size, &recommended);
        output.line(&format!("  {name:<30} ({:>8}){}", format_size(*size), role));
    }

    output.line("");
    output.line("Recommended configuration:");
    output.line("  [ollama]");
    if let Some((name, _)) = &recommended.tier1 {
        output.line(&format!("  tier1_model = \"{name}\""));
    }
    if let Some((name, _)) = &recommended.tier2 {
        output.line(&format!("  tier2_model = \"{name}\""));
    }
    if let Some((name, _)) = &recommended.tier3 {
        output.line(&format!("  tier3_model = \"{name}\""));
    }
    if let Some(name) = &recommended.embedding {
        output.line(&format!("  embedding_model = \"{name}\""));
    }
    output.line("");
    output.line("Note: tier assignment is a size-based placeholder until Phase 2 model routing.");
    Ok(())
}

struct Recommended {
    tier1: Option<(String, u64)>,
    tier2: Option<(String, u64)>,
    tier3: Option<(String, u64)>,
    embedding: Option<String>,
}

fn recommend(models: &[(String, u64)], configured_embedding: &str) -> Recommended {
    let embedding = models
        .iter()
        .find(|(name, _)| name == configured_embedding || name.to_lowercase().contains("embed"))
        .map(|(name, _)| name.clone());

    let mut candidates: Vec<(String, u64)> = models
        .iter()
        .filter(|(name, _)| Some(name) != embedding.as_ref())
        .filter(|(name, _)| {
            let lower = name.to_lowercase();
            lower.contains("coder")
                || lower.contains("code")
                || lower.contains("qwen")
                || lower.contains("llama")
                || lower.contains("deepseek")
        })
        .cloned()
        .collect();
    if candidates.is_empty() {
        candidates = models
            .iter()
            .filter(|(name, _)| Some(name) != embedding.as_ref())
            .cloned()
            .collect();
    }
    candidates.sort_by_key(|(_, size)| *size);

    let tier1 = candidates.first().cloned();
    let tier3 = candidates.last().cloned();
    let tier2 = if candidates.len() >= 3 {
        Some(candidates[candidates.len() / 2].clone())
    } else {
        None
    };
    if candidates.len() == 1 {
        return Recommended {
            tier1: tier1.clone(),
            tier2: None,
            tier3: None,
            embedding,
        };
    }
    Recommended {
        tier1,
        tier2,
        tier3,
        embedding,
    }
}

fn role_for(name: &str, _size: u64, rec: &Recommended) -> String {
    if rec.embedding.as_deref() == Some(name) {
        return "  → Embedding model".to_string();
    }
    if rec.tier1.as_ref().map(|(n, _)| n.as_str()) == Some(name) {
        return "  → Tier-1 (fast)".to_string();
    }
    if rec.tier2.as_ref().map(|(n, _)| n.as_str()) == Some(name) {
        return "  → Tier-2 (balanced)".to_string();
    }
    if rec.tier3.as_ref().map(|(n, _)| n.as_str()) == Some(name) {
        return "  → Tier-3 (quality)".to_string();
    }
    String::new()
}

fn format_size(bytes: u64) -> String {
    if bytes == 0 {
        return "unknown".into();
    }
    let gb = bytes as f64 / 1_073_741_824.0;
    if gb >= 1.0 {
        format!("{gb:.1} GB")
    } else {
        format!("{:.0} MB", bytes as f64 / 1_048_576.0)
    }
}
