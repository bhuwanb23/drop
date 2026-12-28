//! Typed Ollama health-check state and pure assessment logic (sub-phase 2.1).
//!
//! [`check::run_health_check`] produces an immutable [`OllamaState`] from the
//! `/api/version` and `/api/tags` endpoints. This module holds the types and
//! the pure logic (version comparison, name normalization, capability
//! assessment, required-model detection, placeholder tier picks) so it can be
//! unit-tested without HTTP. User-facing message texts live in
//! [`messages`].

pub mod check;
pub mod messages;

use agent_core::config::OllamaConfig;
use serde::{Deserialize, Serialize};

/// Minimum Ollama version the harness relies on (streaming tool calls,
/// multi-input embeddings).
pub const REQUIRED_VERSION: &str = "0.4.0";
const REQUIRED_VERSION_TUPLE: (u32, u32, u32) = (0, 4, 0);

/// One model reported by `GET /api/tags`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OllamaModel {
    /// Normalized (lowercased) model name, tag included when Ollama reports one.
    pub name: String,
    /// `details.family` from the tags payload (empty when absent).
    pub family: String,
    /// `details.parameter_size` parsed to billions ("14B" -> 14.0); 0.0 when unknown.
    pub parameter_count_billions: f32,
    /// `details.quantization_level` (empty when absent).
    pub quantization: String,
    /// On-disk size in bytes (`size` field).
    pub size_bytes: u64,
    /// True when the name contains "embed" or the family is `nomic`.
    pub is_embedding_model: bool,
    /// True for reasoning models (name contains "r1").
    pub is_reasoning_model: bool,
}

impl OllamaModel {
    /// Parse one entry of the `/api/tags` `models` array. Returns `None` when
    /// the entry has no usable `name`.
    pub fn from_tag(value: &serde_json::Value) -> Option<Self> {
        let raw_name = value.get("name")?.as_str()?;
        let name = normalize_model_name(raw_name);
        let details = value.get("details");
        let text_field = |key: &str| {
            details
                .and_then(|d| d.get(key))
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string()
        };
        let family = text_field("family");
        let size_bytes = value.get("size").and_then(|v| v.as_u64()).unwrap_or(0);
        let is_embedding_model = name.contains("embed") || family.eq_ignore_ascii_case("nomic");
        let is_reasoning_model = name.contains("r1") || name.contains("deepseek-r1");
        Some(Self {
            name,
            family,
            parameter_count_billions: parse_parameter_size(&text_field("parameter_size")),
            quantization: text_field("quantization_level"),
            size_bytes,
            is_embedding_model,
            is_reasoning_model,
        })
    }
}

/// Why a health check failed (or, for `VersionTooOld`, merely degraded it).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum OllamaFailureReason {
    /// TCP connection refused — nothing is listening at the host.
    ConnectionRefused,
    /// The request did not complete within its timeout.
    ConnectionTimeout { host: String },
    /// Something answered, but it is not Ollama (non-200 or non-Ollama body).
    WrongService,
    /// Ollama answered but the reported version predates the required minimum.
    VersionTooOld { actual: String, required: String },
    /// The response could not be interpreted as Ollama JSON.
    ParseError { message: String },
}

impl OllamaFailureReason {
    /// Stable variant name for trace payloads and JSON output.
    pub fn name(&self) -> &'static str {
        match self {
            Self::ConnectionRefused => "ConnectionRefused",
            Self::ConnectionTimeout { .. } => "ConnectionTimeout",
            Self::WrongService => "WrongService",
            Self::VersionTooOld { .. } => "VersionTooOld",
            Self::ParseError { .. } => "ParseError",
        }
    }
}

/// Session capability derived from a health check.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum OllamaCapability {
    /// Generative + embedding models present, no warnings.
    FullCapability,
    /// Generative models present but no embedding model (fastembed fallback).
    NoEmbedding,
    /// Embedding models present but nothing can generate.
    NoGenerative,
    /// Ollama unreachable or no models installed at all.
    Unavailable,
    /// Usable, but degraded: see `reason` (mirrors `OllamaState::warnings`).
    CapabilityDegraded { reason: String },
}

impl OllamaCapability {
    /// Stable variant name for trace payloads and JSON output.
    pub fn name(&self) -> &'static str {
        match self {
            Self::FullCapability => "FullCapability",
            Self::NoEmbedding => "NoEmbedding",
            Self::NoGenerative => "NoGenerative",
            Self::Unavailable => "Unavailable",
            Self::CapabilityDegraded { .. } => "CapabilityDegraded",
        }
    }
}

/// Immutable result of one health check, held for the whole session (2.1)
/// and consumed by model selection in 2.2.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OllamaState {
    /// True when Ollama answered `/api/version` (even if degraded or empty).
    pub reachable: bool,
    /// Version string from `/api/version`, when obtained.
    pub version: Option<String>,
    /// True when `version` is at least [`REQUIRED_VERSION`].
    pub version_adequate: bool,
    /// Host that was probed, as configured.
    pub host: String,
    /// All models reported by `/api/tags` (normalized names).
    pub models: Vec<OllamaModel>,
    /// Normalized names of embedding models.
    pub embedding_models: Vec<String>,
    /// Normalized names of generative models.
    pub generative_models: Vec<String>,
    /// Derived capability assessment.
    pub capability: OllamaCapability,
    /// Failure classification; `Some(VersionTooOld)` is warning-class.
    pub failure_reason: Option<OllamaFailureReason>,
    /// Wall-clock duration of the whole check, in milliseconds.
    pub check_duration_ms: u64,
    /// Configured tier/reasoning models missing locally (only populated when
    /// `pull_on_start` is set; streaming pull lands in 2.7). Documented
    /// addition beyond the guide's field list.
    pub missing_required_models: Vec<String>,
    /// Non-fatal degradation notes (version-old, tiny model, missing required).
    /// Documented addition beyond the guide's field list.
    pub warnings: Vec<String>,
}

/// Parse "major.minor.patch"; missing/non-numeric components become 0.
pub fn parse_version(version: &str) -> (u32, u32, u32) {
    let mut parts = [0u32; 3];
    for (slot, part) in parts.iter_mut().zip(version.split('.')) {
        *slot = part.trim().parse().unwrap_or(0);
    }
    (parts[0], parts[1], parts[2])
}

/// True when `version` is at least 0.4.0.
pub fn version_adequate(version: &str) -> bool {
    parse_version(version) >= REQUIRED_VERSION_TUPLE
}

/// Lowercase (and trim) a model name as reported by Ollama or written in config.
pub fn normalize_model_name(name: &str) -> String {
    name.trim().to_lowercase()
}

/// Normalize a config-side model name for comparison: lowercase, and append
/// `:latest` when no tag is present (Ollama's implicit default tag).
pub fn normalize_config_name(name: &str) -> String {
    let lowered = normalize_model_name(name);
    if lowered.contains(':') {
        lowered
    } else {
        format!("{lowered}:latest")
    }
}

/// "14B" -> 14.0, "1.5B" -> 1.5, "671B" -> 671.0, "137M" -> 0.137;
/// unparseable -> 0.0.
pub fn parse_parameter_size(parameter_size: &str) -> f32 {
    let trimmed = parameter_size.trim();
    let (number, divisor) = match trimmed.chars().last() {
        Some('B' | 'b') => (&trimmed[..trimmed.len() - 1], 1.0),
        Some('M' | 'm') => (&trimmed[..trimmed.len() - 1], 1_000.0),
        Some('K' | 'k') => (&trimmed[..trimmed.len() - 1], 1_000_000.0),
        _ => (trimmed, 1.0),
    };
    number.trim().parse::<f32>().unwrap_or(0.0) / divisor
}

/// Capability precedence: Unavailable (unreachable or no models) ->
/// NoGenerative -> NoEmbedding -> CapabilityDegraded (any warning) ->
/// FullCapability.
pub fn assess_capability(
    reachable: bool,
    models: &[OllamaModel],
    warnings: &[String],
) -> OllamaCapability {
    if !reachable || models.is_empty() {
        return OllamaCapability::Unavailable;
    }
    if !models.iter().any(|m| !m.is_embedding_model) {
        return OllamaCapability::NoGenerative;
    }
    if !models.iter().any(|m| m.is_embedding_model) {
        return OllamaCapability::NoEmbedding;
    }
    if !warnings.is_empty() {
        return OllamaCapability::CapabilityDegraded {
            reason: warnings.join("; "),
        };
    }
    OllamaCapability::FullCapability
}

/// Configured tier/reasoning models that are not installed locally. Only
/// computed when `pull_on_start` is set (detection + warnings in 2.1; the
/// streaming pull itself is 2.7). Returns normalized names.
pub fn missing_required_models(config: &OllamaConfig, available_names: &[String]) -> Vec<String> {
    if !config.pull_on_start {
        return Vec::new();
    }
    let mut missing = Vec::new();
    let wanted = [
        config.tier1_model.as_deref(),
        config.tier2_model.as_deref(),
        config.tier3_model.as_deref(),
        config.reasoning_model.as_deref(),
    ];
    for want in wanted.into_iter().flatten() {
        let normalized = normalize_config_name(want);
        if !available_names.contains(&normalized) {
            missing.push(normalized);
        }
    }
    missing
}

/// Placeholder tier assignment (hardware-aware selection lands in 2.2):
/// configured models win when installed, otherwise size-ordered picks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TierPicks {
    pub tier1: Option<String>,
    pub tier2: Option<String>,
    pub tier3: Option<String>,
    pub reasoning: Option<String>,
}

/// Size-ordered placeholder picks: smallest generative -> Tier 1, median ->
/// Tier 2, largest -> Tier 3, first reasoning model -> reasoning slot.
pub fn placeholder_tier_picks(state: &OllamaState, config: &OllamaConfig) -> TierPicks {
    let mut generative: Vec<&OllamaModel> = state
        .models
        .iter()
        .filter(|m| !m.is_embedding_model)
        .collect();
    generative.sort_by(|a, b| {
        a.parameter_count_billions
            .partial_cmp(&b.parameter_count_billions)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.name.cmp(&b.name))
    });
    let smallest = generative.first().map(|m| m.name.clone());
    let largest = generative.last().map(|m| m.name.clone());
    let median = generative.get(generative.len() / 2).map(|m| m.name.clone());
    let reasoning = state
        .models
        .iter()
        .find(|m| m.is_reasoning_model)
        .map(|m| m.name.clone());
    let configured = |want: &Option<String>| -> Option<String> {
        let want = want.as_deref()?;
        let normalized = normalize_config_name(want);
        state
            .models
            .iter()
            .find(|m| m.name == normalized)
            .map(|m| m.name.clone())
    };
    TierPicks {
        tier1: configured(&config.tier1_model).or(smallest),
        tier2: configured(&config.tier2_model).or(median),
        tier3: configured(&config.tier3_model).or(largest),
        reasoning: configured(&config.reasoning_model).or(reasoning),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parameter_size_parses_billions() {
        assert_eq!(parse_parameter_size("14B"), 14.0);
        assert_eq!(parse_parameter_size("1.5B"), 1.5);
        assert_eq!(parse_parameter_size("671B"), 671.0);
        assert_eq!(parse_parameter_size("137M"), 0.137);
        assert_eq!(parse_parameter_size(""), 0.0);
        assert_eq!(parse_parameter_size("unknown"), 0.0);
    }

    #[test]
    fn version_comparison_is_lexicographic() {
        assert!(version_adequate("0.4.0"));
        assert!(version_adequate("0.17.3"));
        assert!(version_adequate("1.0.0"));
        assert!(!version_adequate("0.3.9"));
        assert!(!version_adequate("0.2.0"));
        assert!(!version_adequate(""));
        assert_eq!(parse_version("0.4"), (0, 4, 0));
    }

    #[test]
    fn names_normalize_for_comparison() {
        assert_eq!(
            normalize_model_name("Qwen2.5-Coder:14B"),
            "qwen2.5-coder:14b"
        );
        assert_eq!(
            normalize_config_name("Qwen2.5-Coder"),
            "qwen2.5-coder:latest"
        );
        assert_eq!(normalize_config_name("llama3.2:3b"), "llama3.2:3b");
    }
}
