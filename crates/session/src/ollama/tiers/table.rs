//! Tier-table data and model metadata (sub-phase 2.2): VRAM rows, size
//! ladder, preference derivation, static context windows, VRAM estimation,
//! and the `config init` recommendation block.

use super::super::hardware::{DetectionConfidence, HardwareProfile, InferenceDevice};
use super::super::OllamaModel;

/// Recommended model family for every tier.
pub const MODEL_FAMILY: &str = "qwen2.5-coder";
/// Reasoning model family.
pub const REASONING_FAMILY: &str = "deepseek-r1";
/// Parameter-count ladder (billions), descending.
pub const SIZE_LADDER: &[f32] = &[32.0, 14.0, 7.0, 3.0, 1.5];

/// One VRAM row: minimum effective VRAM (MiB) plus preferred parameter
/// sizes per tier and the row's reasoning preference sizes (deepseek-r1).
pub struct TierRow {
    pub min_vram_mb: u64,
    pub tier1_params: f32,
    pub tier2_params: f32,
    pub tier3_params: f32,
    pub reasoning_params: &'static [f32],
}

/// Primary tier table, evaluated top-down (first row whose minimum the
/// effective VRAM reaches wins).
pub const TIER_ROWS: &[TierRow] = &[
    TierRow {
        min_vram_mb: 48_000,
        tier1_params: 14.0,
        tier2_params: 32.0,
        tier3_params: 32.0,
        reasoning_params: &[32.0, 14.0, 8.0],
    },
    TierRow {
        min_vram_mb: 20_000,
        tier1_params: 7.0,
        tier2_params: 14.0,
        tier3_params: 32.0,
        reasoning_params: &[14.0, 8.0],
    },
    TierRow {
        min_vram_mb: 10_000,
        tier1_params: 3.0,
        tier2_params: 7.0,
        tier3_params: 14.0,
        reasoning_params: &[14.0, 8.0],
    },
    TierRow {
        min_vram_mb: 5_000,
        tier1_params: 1.5,
        tier2_params: 3.0,
        tier3_params: 7.0,
        reasoning_params: &[8.0],
    },
    TierRow {
        min_vram_mb: 2_000,
        tier1_params: 1.5,
        tier2_params: 1.5,
        tier3_params: 3.0,
        reasoning_params: &[],
    },
];

/// First row whose minimum VRAM is met (last row below that).
pub fn row_for_vram(vram_mb: u64) -> &'static TierRow {
    for row in TIER_ROWS {
        if vram_mb >= row.min_vram_mb {
            return row;
        }
    }
    &TIER_ROWS[TIER_ROWS.len() - 1]
}

/// Tier 3 preference floor: never cascade below 7B on big-hardware rows
/// (guide rule for 24GB); smaller rows cascade further down.
pub fn tier3_floor(preferred: f32) -> f32 {
    if preferred >= 14.0 {
        7.0
    } else if preferred >= 7.0 {
        3.0
    } else {
        1.5
    }
}

/// Preference list (family, billions) descending from `preferred` to `floor`.
pub fn preference_list(family: &str, preferred: f32, floor: f32) -> Vec<(String, f32)> {
    SIZE_LADDER
        .iter()
        .copied()
        .filter(|size| *size <= preferred && *size >= floor)
        .map(|size| (family.to_string(), size))
        .collect()
}

/// CPU-inference bands by budget (MiB): (tier1, tier2, tier3) preferred
/// sizes, or None when the budget cannot run any meaningful model (<4GB).
pub fn cpu_row_prefs(budget_mb: u64) -> Option<(f32, f32, f32)> {
    if budget_mb >= 16_384 {
        Some((1.5, 3.0, 7.0))
    } else if budget_mb >= 8_192 {
        Some((3.0, 3.0, 3.0))
    } else if budget_mb >= 4_096 {
        Some((1.5, 1.5, 1.5))
    } else {
        None
    }
}

/// Size label for a ladder entry: 32.0 -> "32b", 1.5 -> "1.5b".
pub fn size_label(params: f32) -> String {
    if (params - 1.5).abs() < 0.01 {
        "1.5b".to_string()
    } else {
        format!("{}b", params as u32)
    }
}

/// Static context-window table (tokens), by model-name prefix.
pub fn context_window_for(model_name: &str) -> u32 {
    const TABLE: &[(&str, u32)] = &[
        ("qwen2.5-coder", 131_072),
        ("deepseek-r1", 131_072),
        ("qwen2.5", 131_072),
        ("llama3.2", 131_072),
        ("llama3.1", 131_072),
        ("phi3", 131_072),
        ("mistral", 32_768),
        ("codestral", 32_768),
        ("gemma2", 8_192),
    ];
    TABLE
        .iter()
        .find(|(prefix, _)| model_name.starts_with(prefix))
        .map_or(8_192, |(_, window)| *window)
}

/// Estimated VRAM (MiB) a model needs: actual on-disk `size_bytes` when
/// known (most accurate), else params × bytes-per-parameter × 1024.
pub fn estimated_vram_mb(model: &OllamaModel) -> u64 {
    if model.size_bytes > 0 {
        return model.size_bytes / (1024 * 1024);
    }
    let quant = model.quantization.to_uppercase();
    let bytes_per_param = if quant.contains("Q8") {
        1.1
    } else if quant.starts_with("F16") || quant.starts_with("F32") {
        2.0
    } else {
        0.6
    };
    (model.parameter_count_billions * bytes_per_param * 1024.0) as u64
}

fn gb_label(mb: u64) -> String {
    if mb >= 1024 && mb.is_multiple_of(1024) {
        format!("{}GB", mb / 1024)
    } else {
        format!("{:.1}GB", mb as f64 / 1024.0)
    }
}

/// Commented tier recommendations for `agent config init`, from the
/// hardware row alone (no availability matching at init time). `None`
/// when detection confidence is Low or no viable CPU band exists.
pub fn recommended_tier_comments(profile: &HardwareProfile) -> Option<String> {
    if profile.detection_confidence == DetectionConfidence::Low {
        return None;
    }
    let (t1, t2, t3, reasoning) = if profile.primary_inference_device == InferenceDevice::Cpu {
        let (a, b, c) = cpu_row_prefs(profile.cpu_inference_budget_mb)?;
        (a, b, c, None)
    } else {
        let row = row_for_vram(profile.primary_inference_vram_mb);
        let reasoning = row
            .reasoning_params
            .first()
            .map(|size| format!("{REASONING_FAMILY}:{}", size_label(*size)));
        (
            row.tier1_params,
            row.tier2_params,
            row.tier3_params,
            reasoning,
        )
    };
    let (label_mb, label) = match profile.primary_inference_device {
        InferenceDevice::AppleSilicon => (
            profile
                .apple_silicon_memory_mb
                .unwrap_or(profile.system_ram_mb),
            "Apple Silicon".to_string(),
        ),
        _ => (
            profile.primary_inference_vram_mb,
            profile
                .primary_gpu_name
                .clone()
                .unwrap_or_else(|| profile.primary_inference_device.label().to_string()),
        ),
    };
    let mut out = format!(
        "# Auto-detected tier assignments based on {} ({label})\n# Uncomment to override:\n",
        gb_label(label_mb)
    );
    out.push_str(&format!(
        "# tier1_model = \"{}:{}\"\n",
        MODEL_FAMILY,
        size_label(t1)
    ));
    out.push_str(&format!(
        "# tier2_model = \"{}:{}\"\n",
        MODEL_FAMILY,
        size_label(t2)
    ));
    out.push_str(&format!(
        "# tier3_model = \"{}:{}\"\n",
        MODEL_FAMILY,
        size_label(t3)
    ));
    if let Some(reasoning) = reasoning {
        out.push_str(&format!("# reasoning_model = \"{reasoning}\"\n"));
    }
    Some(out)
}
