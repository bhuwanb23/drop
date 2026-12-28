//! Tier assignment types (sub-phase 2.2): the `TierAssignment` output
//! struct, its warning/quality/method enums, and the hard-error type.

use serde::{Deserialize, Serialize};

use super::super::hardware::HardwareProfile;

/// Which embedding implementation the session will use.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum EmbeddingModelSelection {
    Ollama(String),
    Fastembed,
}

impl EmbeddingModelSelection {
    /// Display label for reports/logs.
    pub fn label(&self) -> String {
        match self {
            Self::Ollama(name) => name.clone(),
            Self::Fastembed => "fastembed (all-MiniLM-L6-v2)".to_string(),
        }
    }

    pub fn is_fastembed(&self) -> bool {
        matches!(self, Self::Fastembed)
    }
}

/// How the tier assignment was determined (summary when sources mix).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum TierDetectionMethod {
    AutoDetected,
    /// Explicit config overrides won for these tiers (0 = reasoning slot).
    ConfigOverride {
        tiers: Vec<u8>,
    },
    Fallback {
        reason: String,
    },
}

impl TierDetectionMethod {
    /// Compact label for trace payloads and logs.
    pub fn label(&self) -> String {
        match self {
            Self::AutoDetected => "AutoDetected".to_string(),
            Self::ConfigOverride { tiers } => format!("ConfigOverride{tiers:?}"),
            Self::Fallback { reason } => format!("Fallback({reason})"),
        }
    }
}

/// Assessment of assignment quality.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TierQuality {
    Optimal,
    Degraded,
    Minimal,
    Unusable,
}

impl TierQuality {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Optimal => "Optimal",
            Self::Degraded => "Degraded",
            Self::Minimal => "Minimal",
            Self::Unusable => "Unusable",
        }
    }
}

/// Typed, problem-shaped warning about the assignment.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum TierWarning {
    SingleModelAllTiers,
    NoReasoningModel,
    NoEmbeddingModel,
    NonRecommendedModel {
        tier: u8,
        model: String,
    },
    CpuInferenceActive,
    /// `tier: 0` means the combined three-tier footprint.
    LowVramModel {
        tier: u8,
        vram_mb: u64,
        model_requires_mb: u64,
    },
    VersionDegraded,
}

impl TierWarning {
    /// User-facing explanation of this warning.
    pub fn message(&self) -> String {
        match self {
            Self::SingleModelAllTiers => {
                "All tiers use the same model — model routing benefits disabled. \
                 Consider adding smaller models for Tier 1/2 to improve speed."
                    .to_string()
            }
            Self::NoReasoningModel => {
                "No dedicated reasoning model available for HIGH-complexity steps — \
                 the Tier 3 model will handle them."
                    .to_string()
            }
            Self::NoEmbeddingModel => "No embedding model available — using fastembed fallback \
                 (all-MiniLM-L6-v2, 384 dims)."
                .to_string(),
            Self::NonRecommendedModel { tier, model } => format!(
                "Using non-recommended model {model} for Tier {tier}. \
                 Quality may be lower than with Qwen2.5-Coder models."
            ),
            Self::CpuInferenceActive => {
                "CPU inference is 10-50× slower than GPU inference. Response times \
                 of 1-5 minutes per turn are expected for 7B models. Consider \
                 using a machine with a GPU for practical use."
                    .to_string()
            }
            Self::LowVramModel {
                tier: 0,
                vram_mb,
                model_requires_mb,
            } => format!(
                "All three tier models together require approximately {model_requires_mb} MB \
                 of VRAM. With {vram_mb} MB available, Ollama may swap models during phase \
                 transitions, adding latency."
            ),
            Self::LowVramModel {
                tier,
                vram_mb,
                model_requires_mb,
            } => format!(
                "Tier {tier} model may exceed available VRAM: needs \
                 ~{model_requires_mb} MB, {vram_mb} MB available (incl. 15% overhead)."
            ),
            Self::VersionDegraded => {
                "Ollama version is older than the required minimum — streaming tool \
                 calls and multi-input embeddings may be unavailable."
                    .to_string()
            }
        }
    }
}

/// The output consumed by every later Phase 2 component and the PAMR.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TierAssignment {
    pub tier1_model: String,
    pub tier2_model: String,
    pub tier3_model: String,
    pub reasoning_model: Option<String>,
    pub embedding_model: EmbeddingModelSelection,
    pub hardware_profile: HardwareProfile,
    pub detection_method: TierDetectionMethod,
    pub tier_quality: TierQuality,
    /// False only when `tier_quality == Unusable`; startup must abort.
    pub usable: bool,
    pub same_model_all_tiers: bool,
    pub warnings: Vec<TierWarning>,
    pub context_window_tier1: u32,
    pub context_window_tier3: u32,
}

/// Hard failures from assignment: explicit overrides naming unpulled models,
/// or no generative models at all.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TierAssignmentError {
    OverrideUnavailable {
        /// Config key that named the missing model (e.g. "tier3_model").
        tier_label: String,
        /// The configured model name, as written.
        model: String,
        /// Generative models actually available.
        available_generative: Vec<String>,
    },
    NoGenerativeModels,
}
