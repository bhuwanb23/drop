//! Guide user-facing message texts for health-check outcomes.
//!
//! Fatal texts end with "Exiting." and are printed once by the caller before
//! exiting with code 1; warning texts (version-old, degraded capability) do
//! not exit. The refused text is kept under 20 lines (guide test 15).

use super::pull::{DiskShortfall, PullRecommendation};
use super::tiers::table;
use super::tiers::{TierAssignment, TierAssignmentError};
use super::{OllamaFailureReason, OllamaState, REQUIRED_VERSION};

/// Extract the port from a host URL like `http://127.0.0.1:11434/` (fallback 11434).
fn port_of(host: &str) -> String {
    let after_scheme = host.split("://").nth(1).unwrap_or(host);
    let authority = after_scheme.split('/').next().unwrap_or(after_scheme);
    match authority.rsplit(':').next() {
        Some(port) if !port.is_empty() && port.chars().all(|c| c.is_ascii_digit()) => {
            port.to_string()
        }
        _ => "11434".to_string(),
    }
}

/// Nothing is listening at the host (or the connection was refused).
pub fn connection_refused(host: &str) -> String {
    format!(
        "✗ Cannot connect to Ollama at {host}
Ollama is not running or not reachable. To fix:
1. Check if Ollama is installed:
   ollama --version
2. If not installed, download from https://ollama.com/download
3. Start Ollama:
   ollama serve
4. On Windows, verify the port:
   netstat -ano | findstr {port}
5. Or change the host in your config file:
   [ollama]
   host = \"{host}\"

Exiting.",
        port = port_of(host),
    )
}

/// The host accepted a connection (or not) but never answered in time.
pub fn connection_timeout(host: &str) -> String {
    format!(
        "✗ Ollama at {host} did not respond in time.

The server may be starting up, overloaded, or hung. Try:
1. Check that Ollama is running:
   ollama --version
   ollama list
2. Restart Ollama:
   ollama serve
3. On Windows, verify the port:
   netstat -ano | findstr {port}
4. Or point the agent at a different host in your config file:
   [ollama]
   host = \"{host}\"

Exiting.",
        port = port_of(host),
    )
}

/// Something answered, but it is not Ollama.
pub fn wrong_service(host: &str) -> String {
    format!(
        "✗ Something is listening at {host}, but it does not appear to be Ollama.

The server on port {port} responded, but the response was not a valid Ollama
version. It may be a different service (a web server, database, or other API)
using the same port. Check what owns the port:
  netstat -ano | findstr {port}
Then either stop that service or point the agent at Ollama in your config file:
  [ollama]
  host = \"{host}\"

Exiting.",
        port = port_of(host),
    )
}

/// Ollama answered with a body we could not interpret.
pub fn parse_error(host: &str, message: &str) -> String {
    format!(
        "✗ Ollama at {host} responded, but the response could not be understood.

Detail: {message}
Check that the host really runs Ollama (`ollama --version`, `ollama list`),
or fix the [ollama] host setting in your config file.

Exiting."
    )
}

/// Warning-class: older than the required minimum, but still usable.
pub fn version_too_old(actual: &str) -> String {
    format!(
        "⚠ Ollama version {actual} is older than the required minimum {REQUIRED_VERSION}.

Older versions may lack streaming tool-call support and multi-input
embeddings, so some agent capabilities will be degraded. Upgrade Ollama
from https://ollama.com/download to restore full support."
    )
}

/// Ollama is up but has zero models installed.
pub fn no_models() -> String {
    "✗ Ollama is running but no models are installed.

Ollama needs at least one generative model and one embedding model.

Recommended starting setup (a single model covers all tiers):
  ollama pull qwen2.5-coder:14b
  ollama pull nomic-embed-text

For constrained hardware (8 GB VRAM):
  ollama pull llama3.2:3b
  ollama pull nomic-embed-text

Run these commands, then restart the agent.

Exiting."
        .to_string()
}

/// Ollama has embedding models but nothing can generate.
pub fn no_generative(embedding_models: &[String]) -> String {
    format!(
        "✗ Ollama has embedding models ({}) but no generative (LLM) models.

The agent needs a generative model to write and edit code. Pull one, e.g.:
  ollama pull qwen2.5-coder:14b

Exiting.",
        embedding_models.join(", ")
    )
}

/// Warning-class: generative models exist but no embedding model — the
/// built-in fastembed model covers semantic search instead.
pub fn partial_capability(state: &OllamaState) -> String {
    let generative = state
        .models
        .iter()
        .filter(|m| !m.is_embedding_model)
        .map(|m| format!("{} ({:.1}B)", m.name, m.parameter_count_billions))
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        "⚠ No embedding model available (generative: {generative}).

Semantic search will use the built-in fastembed model (all-MiniLM-L6-v2)
instead; this works offline but is weaker than a pulled embedding model.
For native embeddings run:
  ollama pull nomic-embed-text"
    )
}

/// The single fatal message for a failed check, dispatched on the failure
/// classification (falling back to the capability when no reason is recorded).
pub fn fatal_message(state: &OllamaState) -> String {
    match &state.failure_reason {
        Some(OllamaFailureReason::ConnectionRefused) => connection_refused(&state.host),
        Some(OllamaFailureReason::ConnectionTimeout { .. }) => connection_timeout(&state.host),
        Some(OllamaFailureReason::WrongService) => wrong_service(&state.host),
        Some(OllamaFailureReason::ParseError { message }) => parse_error(&state.host, message),
        Some(OllamaFailureReason::VersionTooOld { actual, .. }) => version_too_old(actual),
        None if state.models.is_empty() => no_models(),
        None => no_generative(&state.embedding_models),
    }
}

/// Hard error text for an explicit tier override naming an unpulled model
/// (guide §Override Validation): actionable, ends with "Exiting.".
pub fn override_unavailable(err: &TierAssignmentError) -> String {
    let TierAssignmentError::OverrideUnavailable {
        tier_label,
        model,
        available_generative,
    } = err
    else {
        return no_models();
    };
    let list = if available_generative.is_empty() {
        "  (none)".to_string()
    } else {
        available_generative
            .iter()
            .map(|name| format!("  {name}"))
            .collect::<Vec<_>>()
            .join("\n")
    };
    let suggestion = available_generative
        .first()
        .cloned()
        .unwrap_or_else(|| "qwen2.5-coder:14b".to_string());
    format!(
        "ERROR: Configured {tier_label} '{model}' is not available in Ollama.\n\n\
Available generative models:\n{list}\n\n\
Options:\n\
  1. Pull the configured model: ollama pull {model}\n\
  2. Update config to an available model: {tier_label} = \"{suggestion}\"\n\
  3. Remove the config override for auto-detection\n\n\
Agent cannot start with an invalid tier configuration. Exiting."
    )
}

/// Fatal assignment error message, dispatched on the error kind.
pub fn assignment_error(err: &TierAssignmentError) -> String {
    match err {
        TierAssignmentError::OverrideUnavailable { .. } => override_unavailable(err),
        TierAssignmentError::NoGenerativeModels => no_models(),
    }
}

/// Fatal text for an assignment the hardware cannot run (CPU budget < 4GB).
pub fn unusable_assignment(assignment: &TierAssignment) -> String {
    let profile = &assignment.hardware_profile;
    format!(
        "✗ No viable model configuration for this hardware.\n\n\
Detected: {} with {} MB inference budget (system RAM {} MB).\n\
CPU inference needs at least 4096 MB of budget (8 GB RAM) for even the \
smallest recommended models. Add RAM or a GPU, or free memory and restart.\n\n\
Exiting.",
        profile.primary_inference_device.label(),
        profile.cpu_inference_budget_mb,
        profile.system_ram_mb
    )
}

fn gb_text(gb: f32) -> String {
    if gb < 1.0 {
        format!("{} MB", (gb * 1000.0).round() as u64)
    } else {
        format!("{gb:.1} GB")
    }
}

/// Minutes to download `gb` at 10 Mbps (guide estimate basis).
fn pull_minutes(gb: f32) -> u64 {
    (gb * 800.0 / 60.0).ceil() as u64
}

/// Next smaller ladder model in the same family (disk/failure hint).
fn smaller_suggestion(model: &str) -> Option<(String, f32)> {
    let family = model.split(':').next()?;
    if family != table::MODEL_FAMILY {
        return None;
    }
    let tag = model.rsplit(':').next()?;
    let digits: String = tag
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '.')
        .collect();
    let current: f32 = digits.parse().ok()?;
    // Ladder is descending, so the first smaller entry is the
    // next-size-down (the largest model below the current one).
    let smaller = *table::SIZE_LADDER.iter().find(|&&size| size < current)?;
    let name = format!("{family}:{}", table::size_label(smaller));
    let gb = super::pull::estimated_size_gb(&name);
    Some((name, gb))
}

/// Pull recommendation for `pull_on_start = false` (guide layout):
/// minimum viable model, hardware tier set, embedding, quick start.
pub fn pull_recommendation(rec: &PullRecommendation) -> String {
    let mut out = String::from("Model setup required — some models are missing.\n");
    out.push_str(&format!(
        "\nMINIMUM (required to start):\n  ollama pull {}  # {} — ~{} min on 10 Mbps\n",
        rec.minimum,
        gb_text(super::pull::estimated_size_gb(&rec.minimum)),
        pull_minutes(super::pull::estimated_size_gb(&rec.minimum))
    ));
    if !rec.tiers.is_empty() {
        out.push_str("\nRECOMMENDED for your hardware:\n");
        for (tier, name, gb) in &rec.tiers {
            out.push_str(&format!(
                "  ollama pull {name}  # {} — Tier {tier}\n",
                gb_text(*gb)
            ));
        }
    }
    if let Some(embedding) = &rec.embedding {
        let gb = super::pull::estimated_size_gb(embedding);
        out.push_str(&format!(
            "\nSEMANTIC SEARCH (optional but recommended):\n  ollama pull {embedding}  # {} — ~{} min on 10 Mbps\n",
            gb_text(gb),
            pull_minutes(gb)
        ));
    }
    let quick_gb = super::pull::estimated_size_gb(&rec.quick_start);
    out.push_str(&format!(
        "\nQUICK START (1 command):\n  ollama pull {}  # {} — ~{} min on 10 Mbps\n",
        rec.quick_start,
        gb_text(quick_gb),
        pull_minutes(quick_gb)
    ));
    out.push_str(
        "\nTimes estimated for a 10 Mbps connection. Or set pull_on_start = true\n\
         in .agent/config.toml to pull automatically at session start.",
    );
    out
}

/// Fatal disk-space block for required pulls (guide layout).
pub fn disk_shortfall(shortfall: &DiskShortfall) -> String {
    let mut out =
        String::from("ERROR: Insufficient disk space for required model pulls\n\nRequired:\n");
    for (name, gb) in &shortfall.required {
        out.push_str(&format!("  {name}   ({})\n", gb_text(*gb)));
    }
    out.push_str(&format!(
        "Available: {:.1} GB on this disk (where Ollama stores models)\nRequired: {:.1} GB\nShortfall: {:.1} GB",
        shortfall.available_gb, shortfall.required_gb, shortfall.shortfall_gb
    ));
    if let Some((name, _)) = shortfall.required.last() {
        if let Some((suggestion, gb)) = smaller_suggestion(name) {
            out.push_str(&format!(
                "\n\nFree up space or use a smaller model:\n  ollama pull {suggestion}   ({})",
                gb_text(gb)
            ));
        } else {
            out.push_str("\n\nFree up space and restart.");
        }
    }
    out.push_str("\n\nExiting.");
    out
}

/// Fatal text when a required pull exhausts its retries (guide layout).
pub fn pull_failed(model: &str, error: &str, attempts: u32, task: Option<&str>) -> String {
    let mut out = format!(
        "ERROR: Required model pull failed after {attempts} attempts\n\n\
Failed model: {model}\nLast error: {error}\n\n\
Manual pull command:\n  ollama pull {model}"
    );
    if let Some(task) = task {
        out.push_str(&format!("\n\nAfter manual pull, run: agent run \"{task}\""));
    }
    out.push_str("\n\nExiting.");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refused_message_is_short_and_complete() {
        let text = connection_refused("http://127.0.0.1:11434");
        assert!(text.lines().count() < 20, "lines: {}", text.lines().count());
        assert!(text.contains("http://127.0.0.1:11434"));
        assert!(text.contains("ollama serve"));
        assert!(text.contains("host = "));
        assert!(text.trim_end().ends_with("Exiting."));
    }

    #[test]
    fn wrong_service_mentions_different_service() {
        let text = wrong_service("http://localhost:11434");
        assert!(text.contains("different service"));
        assert!(text.contains("11434"));
    }

    #[test]
    fn port_extraction_handles_urls() {
        assert_eq!(port_of("http://127.0.0.1:9999/"), "9999");
        assert_eq!(port_of("http://localhost"), "11434");
    }
}
