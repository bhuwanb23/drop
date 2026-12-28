//! `agent config check-ollama` (sub-phase 2.1 rebuild): runs the session
//! health check (`/api/version` + `/api/tags`) and prints a human report —
//! Connection / Available Models / Tier Assignment (placeholder) / Hardware
//! Assessment (pending 2.2) / Capability Assessment — or, with `--json`, the
//! serialized `OllamaState` on stdout. Exit code 0 when Ollama is reachable,
//! 1 otherwise.

use agent_core::config::{self, OllamaConfig};
use agent_core::types::AgentError;
use session::ollama::check::{TAGS_TIMEOUT, VERSION_TIMEOUT};
use session::ollama::{
    placeholder_tier_picks, OllamaCapability, OllamaModel, OllamaState, REQUIRED_VERSION,
};

use crate::cli::GlobalArgs;
use crate::output::Output;

pub fn execute(global: &GlobalArgs, output: &Output, json: bool) -> Result<(), AgentError> {
    let root = &global.resolved_project_root;
    let loaded = config::load_project(root, cfg!(feature = "browser"), config::axe_in_path())
        .map_err(|e| AgentError::Config {
            message: e.to_string(),
            field: None,
        })?;
    for warning in &loaded.warnings {
        output.warn(warning);
    }

    let ollama_config = &loaded.config.ollama;
    let state = session::run_health_check(
        &ollama_config.host,
        VERSION_TIMEOUT,
        TAGS_TIMEOUT,
        ollama_config,
    );

    if json {
        let text = serde_json::to_string_pretty(&state).map_err(|e| AgentError::Ollama {
            message: format!("could not serialize health-check state: {e}"),
            model: None,
            status_code: None,
        })?;
        println!("{text}");
        return status_of(&state);
    }

    print_human(output, &state, ollama_config);
    if !state.reachable {
        output.line(&session::ollama::messages::fatal_message(&state));
    }
    status_of(&state)
}

fn status_of(state: &OllamaState) -> Result<(), AgentError> {
    if state.reachable {
        Ok(())
    } else {
        Err(AgentError::Ollama {
            message: "Ollama is not reachable; see output above".to_string(),
            model: None,
            status_code: None,
        })
    }
}

fn format_size(bytes: u64) -> String {
    const MIB: f64 = 1024.0 * 1024.0;
    let value = bytes as f64;
    if value >= MIB * 1024.0 {
        format!("{:.1} GB", value / (MIB * 1024.0))
    } else {
        format!("{:.0} MB", value / MIB)
    }
}

fn shown(value: &Option<String>) -> &str {
    value.as_deref().unwrap_or("—")
}

fn model_line(model: &OllamaModel) -> String {
    let mut line = format!(
        "    {} — {:.1}B, {}, {}",
        model.name,
        model.parameter_count_billions,
        format_size(model.size_bytes),
        if model.quantization.is_empty() {
            "unknown quantization"
        } else {
            &model.quantization
        }
    );
    if model.is_reasoning_model {
        line.push_str(" [reasoning]");
    }
    line
}

fn print_human(output: &Output, state: &OllamaState, config: &OllamaConfig) {
    output.line("Ollama Health Check");
    output.line("===================");
    output.line("");
    output.line("Connection");
    output.line(&format!("  Host: {}", state.host));
    if state.reachable {
        output.line(&format!(
            "  Status: ✓ reachable (checked in {} ms)",
            state.check_duration_ms
        ));
    } else {
        output.line("  Status: ✗ unreachable");
    }
    match &state.version {
        Some(version) if state.version_adequate => {
            output.line(&format!(
                "  Version: {version} ✓ adequate (≥ {REQUIRED_VERSION})"
            ));
        }
        Some(version) => {
            output.line(&format!(
                "  Version: {version} ⚠ too old (minimum {REQUIRED_VERSION})"
            ));
        }
        None => output.line("  Version: unknown"),
    }
    if let Some(reason) = &state.failure_reason {
        output.line(&format!("  Failure: {}", reason.name()));
    }
    output.line("");
    output.line("Available Models");
    let generative: Vec<&OllamaModel> = state
        .models
        .iter()
        .filter(|m| !m.is_embedding_model)
        .collect();
    let embedding: Vec<&OllamaModel> = state
        .models
        .iter()
        .filter(|m| m.is_embedding_model)
        .collect();
    output.line(&format!("  Generative ({}):", generative.len()));
    for model in &generative {
        output.line(&model_line(model));
    }
    output.line(&format!("  Embedding ({}):", embedding.len()));
    for model in &embedding {
        output.line(&model_line(model));
    }
    if state.models.is_empty() {
        output.line("  (no models reported)");
    }
    output.line("");
    output.line("Tier Assignment");
    let picks = placeholder_tier_picks(state, config);
    output.line(&format!("  Tier 1 (fastest): {}", shown(&picks.tier1)));
    output.line(&format!("  Tier 2 (balanced): {}", shown(&picks.tier2)));
    output.line(&format!("  Tier 3 (most capable): {}", shown(&picks.tier3)));
    output.line(&format!("  Reasoning: {}", shown(&picks.reasoning)));
    let embedding_pick = if state.embedding_models.contains(&config.embedding_model) {
        config.embedding_model.clone()
    } else {
        state
            .embedding_models
            .first()
            .cloned()
            .unwrap_or_else(|| "(fallback: fastembed all-MiniLM-L6-v2)".to_string())
    };
    output.line(&format!("  Embedding: {embedding_pick}"));
    output.line("  (placeholder picks by parameter size — hardware-aware tiers land in 2.2)");
    output.line("");
    output.line("Hardware Assessment");
    output.line("  VRAM probe pending Phase 2.2.");
    output.line("");
    output.line("Capability Assessment");
    match &state.capability {
        OllamaCapability::FullCapability => {
            output.line("  ✓ FullCapability — generative and embedding models available");
        }
        OllamaCapability::NoEmbedding => {
            output.line("  ⚠ NoEmbedding — semantic search falls back to built-in fastembed");
        }
        OllamaCapability::NoGenerative => {
            output.line("  ✗ NoGenerative — no model can generate responses");
        }
        OllamaCapability::Unavailable => {
            output.line("  ✗ Unavailable — Ollama unreachable or no models installed");
        }
        OllamaCapability::CapabilityDegraded { reason } => {
            output.line(&format!("  ⚠ CapabilityDegraded — {reason}"));
        }
    }
    for warning in &state.warnings {
        output.line(&format!("  ⚠ {warning}"));
    }
}
