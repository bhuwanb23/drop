//! Tier assignment engine (sub-phase 2.2): combines `OllamaState` with a
//! `HardwareProfile` to select the best available model per tier.
//!
//! Resolution per tier: explicit config override (hard error when the named
//! model is not pulled) → tier-table preference list (exact name, then
//! family+size fuzzy match) → size-ordered fallback over non-reasoning
//! generative models. No exclusivity: one model may serve several tiers.

pub mod table;
pub mod types;

pub use types::{
    EmbeddingModelSelection, TierAssignment, TierAssignmentError, TierDetectionMethod, TierQuality,
    TierWarning,
};

use agent_core::config::OllamaConfig;

use super::hardware::{detect_hardware, HardwareProfile, InferenceDevice};
use super::{normalize_config_name, OllamaModel, OllamaState};

/// Reasoning preference sizes used on CPU-only profiles (guide is silent;
/// the smallest reasoning model is the least-bad CPU option).
const CPU_REASONING_SIZES: &[f32] = &[8.0];

/// Probe hardware, then assign tiers (the session-start convenience path).
pub fn detect_and_assign(
    state: &OllamaState,
    config: &OllamaConfig,
) -> Result<TierAssignment, TierAssignmentError> {
    let profile = detect_hardware();
    assign_tiers(state, config, &profile)
}

fn family_of(name: &str) -> &str {
    name.split(':').next().unwrap_or(name)
}

/// Family+size fuzzy match: same family and same parameter size
/// (`qwen2.5-coder:14b-instruct-q4_K_M` satisfies preference `14b`).
fn matches_preference(model: &OllamaModel, preference: &(String, f32)) -> bool {
    family_of(&model.name) == preference.0
        && (model.parameter_count_billions - preference.1).abs() < 0.01
}

/// Walk a preference list: exact name first per entry, then fuzzy.
/// Returns the model and whether it was the first preference.
fn find_preference<'a>(
    models: &[&'a OllamaModel],
    preferences: &[(String, f32)],
) -> Option<(&'a OllamaModel, bool)> {
    for (index, preference) in preferences.iter().enumerate() {
        let exact_name = format!("{}:{}", preference.0, table::size_label(preference.1));
        if let Some(model) = models.iter().find(|m| m.name == exact_name) {
            return Some((model, index == 0));
        }
        if let Some(model) = models.iter().find(|m| matches_preference(m, preference)) {
            return Some((model, index == 0));
        }
    }
    None
}

fn resolve_override<'a>(models: &[&'a OllamaModel], want: &str) -> Option<&'a OllamaModel> {
    let normalized = normalize_config_name(want);
    models.iter().copied().find(|m| m.name == normalized)
}

fn size_ordered<'a>(models: &[&'a OllamaModel]) -> Vec<&'a OllamaModel> {
    let mut ordered: Vec<&OllamaModel> = models.to_vec();
    ordered.sort_by(|a, b| {
        a.parameter_count_billions
            .partial_cmp(&b.parameter_count_billions)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.name.cmp(&b.name))
    });
    ordered
}

fn fallback_for<'a>(ordered: &[&'a OllamaModel], tier: u8) -> &'a OllamaModel {
    match tier {
        1 => ordered[0],
        3 => ordered[ordered.len() - 1],
        _ => ordered[ordered.len() / 2],
    }
}

fn inflated(estimated_mb: u64) -> u64 {
    (estimated_mb as f64 * 1.15).ceil() as u64
}

struct Choice {
    model: OllamaModel,
    overridden: bool,
    first_preference: bool,
    fell_back: bool,
}

/// Assign tiers from state + config + hardware profile (pure; the caller
/// supplies the profile so tests need no real hardware).
pub fn assign_tiers(
    state: &OllamaState,
    config: &OllamaConfig,
    profile: &HardwareProfile,
) -> Result<TierAssignment, TierAssignmentError> {
    let generative: Vec<&OllamaModel> = state
        .models
        .iter()
        .filter(|m| !m.is_embedding_model)
        .collect();
    if generative.is_empty() {
        return Err(TierAssignmentError::NoGenerativeModels);
    }
    let available_names: Vec<String> = generative.iter().map(|m| m.name.clone()).collect();
    let override_err = |tier_label: &str, model: &str| TierAssignmentError::OverrideUnavailable {
        tier_label: tier_label.to_string(),
        model: model.to_string(),
        available_generative: available_names.clone(),
    };

    let cpu = profile.primary_inference_device == InferenceDevice::Cpu;
    let (t1_size, t2_size, t3_size, reasoning_sizes, unusable): (f32, f32, f32, &[f32], bool) =
        if cpu {
            match table::cpu_row_prefs(profile.cpu_inference_budget_mb) {
                Some((a, b, c)) => (a, b, c, CPU_REASONING_SIZES, false),
                None => (1.5, 1.5, 1.5, &[], true),
            }
        } else {
            let row = table::row_for_vram(profile.primary_inference_vram_mb);
            (
                row.tier1_params,
                row.tier2_params,
                row.tier3_params,
                row.reasoning_params,
                false,
            )
        };

    let non_reasoning: Vec<&OllamaModel> = generative
        .iter()
        .filter(|m| !m.is_reasoning_model)
        .copied()
        .collect();
    let fallback_pool: &[&OllamaModel] = if non_reasoning.is_empty() {
        &generative
    } else {
        &non_reasoning
    };
    let ordered = size_ordered(fallback_pool);

    let choose = |tier: u8, want: Option<&str>, prefs: &[(String, f32)]| {
        if let Some(want) = want {
            return match resolve_override(&generative, want) {
                Some(model) => Ok(Choice {
                    model: model.clone(),
                    overridden: true,
                    first_preference: true,
                    fell_back: false,
                }),
                None => Err(override_err(&format!("tier{tier}_model"), want)),
            };
        }
        if !unusable {
            if let Some((model, first)) = find_preference(&generative, prefs) {
                return Ok(Choice {
                    model: model.clone(),
                    overridden: false,
                    first_preference: first,
                    fell_back: false,
                });
            }
        }
        Ok(Choice {
            model: fallback_for(&ordered, tier).clone(),
            overridden: false,
            first_preference: false,
            fell_back: true,
        })
    };

    let t1_prefs = table::preference_list(table::MODEL_FAMILY, t1_size, 1.5);
    let t2_prefs = table::preference_list(table::MODEL_FAMILY, t2_size, 1.5);
    let t3_prefs =
        table::preference_list(table::MODEL_FAMILY, t3_size, table::tier3_floor(t3_size));
    let c1 = choose(1, config.tier1_model.as_deref(), &t1_prefs)?;
    let c2 = choose(2, config.tier2_model.as_deref(), &t2_prefs)?;
    let c3 = choose(3, config.tier3_model.as_deref(), &t3_prefs)?;

    let mut reasoning_overridden = false;
    let (reasoning_model, reasoning_dedicated): (Option<String>, bool) =
        if let Some(want) = config.reasoning_model.as_deref() {
            reasoning_overridden = true;
            match resolve_override(&generative, want) {
                Some(model) => (Some(model.name.clone()), model.is_reasoning_model),
                None => return Err(override_err("reasoning_model", want)),
            }
        } else if reasoning_sizes.is_empty() {
            (None, false)
        } else {
            let mut prefs: Vec<(String, f32)> = reasoning_sizes
                .iter()
                .map(|size| (table::REASONING_FAMILY.to_string(), *size))
                .collect();
            prefs.push((table::MODEL_FAMILY.to_string(), 32.0));
            prefs.push((table::MODEL_FAMILY.to_string(), 14.0));
            match find_preference(&generative, &prefs) {
                Some((model, _)) => (Some(model.name.clone()), model.is_reasoning_model),
                None => {
                    let model = ordered[ordered.len() - 1];
                    (Some(model.name.clone()), model.is_reasoning_model)
                }
            }
        };

    let embedding_model = {
        let want = normalize_config_name(&config.embedding_model);
        if state.embedding_models.contains(&want) {
            EmbeddingModelSelection::Ollama(want)
        } else if let Some(first) = state.embedding_models.first() {
            EmbeddingModelSelection::Ollama(first.clone())
        } else {
            EmbeddingModelSelection::Fastembed
        }
    };

    // VRAM validation pass (informational; never blocks here).
    let available_mb = profile.primary_inference_vram_mb;
    let mut low_vram: Vec<TierWarning> = Vec::new();
    for (tier, choice) in [(1, &c1), (2, &c2), (3, &c3)] {
        let required = inflated(table::estimated_vram_mb(&choice.model));
        if required > available_mb {
            low_vram.push(TierWarning::LowVramModel {
                tier,
                vram_mb: available_mb,
                model_requires_mb: required,
            });
        }
    }
    let mut distinct_names: Vec<&str> = Vec::new();
    let mut combined_est: u64 = 0;
    for choice in [&c1, &c2, &c3] {
        if !distinct_names.contains(&choice.model.name.as_str()) {
            distinct_names.push(choice.model.name.as_str());
            combined_est += table::estimated_vram_mb(&choice.model);
        }
    }
    if distinct_names.len() > 1 {
        let required = inflated(combined_est);
        if required > available_mb {
            low_vram.push(TierWarning::LowVramModel {
                tier: 0,
                vram_mb: available_mb,
                model_requires_mb: required,
            });
        }
    }

    let same_model_all_tiers = c1.model.name == c2.model.name && c2.model.name == c3.model.name;
    let any_fell_back = c1.fell_back || c2.fell_back || c3.fell_back;
    let any_not_first = !c1.first_preference || !c2.first_preference || !c3.first_preference;
    let has_low_vram = !low_vram.is_empty();
    let tier_quality = if unusable {
        TierQuality::Unusable
    } else if c3.model.parameter_count_billions <= 3.0 {
        TierQuality::Minimal
    } else if cpu || any_fell_back || any_not_first || has_low_vram {
        TierQuality::Degraded
    } else {
        TierQuality::Optimal
    };

    let mut overridden_tiers: Vec<u8> = Vec::new();
    if reasoning_overridden {
        overridden_tiers.push(0);
    }
    if c1.overridden {
        overridden_tiers.push(1);
    }
    if c2.overridden {
        overridden_tiers.push(2);
    }
    if c3.overridden {
        overridden_tiers.push(3);
    }
    let detection_method = if !overridden_tiers.is_empty() {
        TierDetectionMethod::ConfigOverride {
            tiers: overridden_tiers,
        }
    } else if any_fell_back {
        TierDetectionMethod::Fallback {
            reason: "preferred models not pulled; size-ordered fallback used".to_string(),
        }
    } else {
        TierDetectionMethod::AutoDetected
    };

    let mut warnings: Vec<TierWarning> = Vec::new();
    if same_model_all_tiers {
        warnings.push(TierWarning::SingleModelAllTiers);
    }
    if reasoning_model.is_none() || !reasoning_dedicated {
        warnings.push(TierWarning::NoReasoningModel);
    }
    if embedding_model.is_fastembed() {
        warnings.push(TierWarning::NoEmbeddingModel);
    }
    for (tier, choice) in [(1, &c1), (2, &c2), (3, &c3)] {
        if choice.fell_back {
            warnings.push(TierWarning::NonRecommendedModel {
                tier,
                model: choice.model.name.clone(),
            });
        }
    }
    if cpu {
        warnings.push(TierWarning::CpuInferenceActive);
    }
    warnings.extend(low_vram);
    if !state.version_adequate {
        warnings.push(TierWarning::VersionDegraded);
    }

    Ok(TierAssignment {
        context_window_tier1: table::context_window_for(&c1.model.name),
        context_window_tier3: table::context_window_for(&c3.model.name),
        tier1_model: c1.model.name.clone(),
        tier2_model: c2.model.name.clone(),
        tier3_model: c3.model.name.clone(),
        reasoning_model,
        embedding_model,
        hardware_profile: profile.clone(),
        detection_method,
        tier_quality,
        usable: !unusable,
        same_model_all_tiers,
        warnings,
    })
}
