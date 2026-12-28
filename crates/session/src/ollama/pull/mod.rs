//! Pull-on-start evaluation (sub-phase 2.7): decides which models must
//! be pulled from the gap between the tier assignment/config and what
//! the health check found, checks disk space for required pulls, and
//! builds the hardware-aware recommendation shown when
//! `pull_on_start = false`. The streaming executor lives in
//! [`executor`]; [`executor::ensure_models`] orchestrates the flow.

pub mod ensure;
pub mod executor;

use std::path::{Path, PathBuf};

use agent_core::config::OllamaConfig;

use super::hardware::{HardwareProfile, InferenceDevice};
use super::tiers::table;
use super::tiers::types::{TierAssignment, TierQuality};
use super::{normalize_config_name, OllamaState};

/// Why a model is a pull candidate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PullReason {
    /// Explicitly configured (tier/reasoning override), missing locally.
    RequiredByConfig,
    /// No generative model available at all — the agent cannot operate.
    RequiredForOperation,
    /// Would improve tier quality for the detected hardware.
    RecommendedForHardware,
    /// Would enable Ollama-backed semantic search (vs fastembed).
    RecommendedEmbedding,
}

impl PullReason {
    /// Queue rank: required reasons first, embedding last.
    pub fn rank(self) -> u8 {
        match self {
            Self::RequiredByConfig => 1,
            Self::RequiredForOperation => 2,
            Self::RecommendedForHardware => 3,
            Self::RecommendedEmbedding => 4,
        }
    }

    /// Required pulls block session start; recommended ones do not.
    pub fn is_required(self) -> bool {
        matches!(self, Self::RequiredByConfig | Self::RequiredForOperation)
    }
}

/// One model the pull executor should fetch.
#[derive(Debug, Clone, PartialEq)]
pub struct PullCandidate {
    pub model_name: String,
    pub pull_reason: PullReason,
    pub is_required: bool,
    /// Estimated download size in GB (display + disk pre-check).
    pub estimated_size_gb: f32,
    /// Tier this model would fill after pulling; `None` for embedding.
    pub would_serve_tier: Option<u8>,
    /// Ordering key (1 = pull first); mirrors the reason rank.
    pub priority: u8,
}

fn candidate(model_name: String, reason: PullReason, tier: Option<u8>) -> PullCandidate {
    PullCandidate {
        estimated_size_gb: estimated_size_gb(&model_name),
        is_required: reason.is_required(),
        priority: reason.rank(),
        model_name,
        pull_reason: reason,
        would_serve_tier: tier,
    }
}

/// Estimated download size (GB) for a model name. Ladder entries use
/// the qwen2.5-coder Q4 sizes; embedding models ≈ 0.27 GB; unknown
/// names fall back to `params × 0.65` GB (or a mid-size default).
pub fn estimated_size_gb(model_name: &str) -> f32 {
    let lower = model_name.to_lowercase();
    if lower.contains("embed") {
        return 0.27;
    }
    if let Some(params) = parse_params_tag(&lower) {
        const TABLE: &[(f32, f32)] = &[
            (1.5, 1.0),
            (3.0, 1.9),
            (7.0, 4.7),
            (14.0, 9.0),
            (32.0, 20.0),
        ];
        for (known, gb) in TABLE {
            if (params - known).abs() < 0.01 {
                return *gb;
            }
        }
        return (params * 0.65).max(0.1);
    }
    4.7
}

fn parse_params_tag(name: &str) -> Option<f32> {
    let tag = name.rsplit(':').next()?;
    let digits: String = tag
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '.')
        .collect();
    digits.parse().ok()
}

/// Preferred (tier1, tier2, tier3) parameter sizes for a profile: the
/// VRAM tier-table row, or the CPU budget band on CPU-only machines.
fn row_params(profile: &HardwareProfile) -> (f32, f32, f32) {
    if profile.primary_inference_device == InferenceDevice::Cpu {
        table::cpu_row_prefs(profile.cpu_inference_budget_mb).unwrap_or((1.5, 1.5, 3.0))
    } else {
        let row = table::row_for_vram(profile.primary_inference_vram_mb);
        (row.tier1_params, row.tier2_params, row.tier3_params)
    }
}

fn ladder_name(params: f32) -> String {
    format!("{}:{}", table::MODEL_FAMILY, table::size_label(params))
}

/// Evaluate pull candidates from the gap between requirements and the
/// health-check state. `assignment` is `None` when tier assignment
/// hard-failed (missing override / no generative models) — the
/// config/state conditions still apply; the embedding condition then
/// keys off the configured embedding model directly.
pub fn evaluate(
    state: &OllamaState,
    config: &OllamaConfig,
    profile: &HardwareProfile,
    assignment: Option<&TierAssignment>,
) -> Vec<PullCandidate> {
    let mut out: Vec<PullCandidate> = Vec::new();
    let present = |normalized: &str| state.models.iter().any(|m| m.name == normalized);

    // C1 — explicitly configured models that are missing.
    let overrides: [(Option<&str>, Option<u8>); 4] = [
        (config.tier1_model.as_deref(), Some(1)),
        (config.tier2_model.as_deref(), Some(2)),
        (config.tier3_model.as_deref(), Some(3)),
        (config.reasoning_model.as_deref(), None),
    ];
    for (want, tier) in overrides {
        if let Some(want) = want {
            let normalized = normalize_config_name(want);
            if !present(&normalized) {
                push_new(
                    &mut out,
                    candidate(normalized, PullReason::RequiredByConfig, tier),
                );
            }
        }
    }

    // C2 — no generative model at all: pull the row's balanced tier.
    let (t1, t2, t3) = row_params(profile);
    if state.generative_models.is_empty() {
        let name = ladder_name(t2);
        push_new(
            &mut out,
            candidate(name, PullReason::RequiredForOperation, Some(2)),
        );
    } else if let Some(assignment) = assignment {
        // C4 — tier collapse onto one small model: offer the row set.
        if assignment.same_model_all_tiers && assignment.tier_quality != TierQuality::Optimal {
            for (tier, params) in [(1u8, t1), (2, t2), (3, t3)] {
                let name = ladder_name(params);
                if !present(&normalize_config_name(&name)) {
                    push_new(
                        &mut out,
                        candidate(name, PullReason::RecommendedForHardware, Some(tier)),
                    );
                }
            }
        }
    }

    // C3 — embedding fallback to fastembed while the configured
    // Ollama embedding model is missing (optional quality pull).
    let wants_ollama_embedding = match assignment {
        Some(a) => a.embedding_model.is_fastembed(),
        None => true,
    };
    if wants_ollama_embedding && !config.embedding_model.trim().is_empty() {
        let name = normalize_config_name(&config.embedding_model);
        if !state.embedding_models.iter().any(|m| m == &name) {
            push_new(
                &mut out,
                candidate(name, PullReason::RecommendedEmbedding, None),
            );
        }
    }

    out.sort_by(|a, b| {
        a.priority
            .cmp(&b.priority)
            .then_with(|| {
                a.estimated_size_gb
                    .partial_cmp(&b.estimated_size_gb)
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .then_with(|| a.model_name.cmp(&b.model_name))
    });
    out
}

fn push_new(out: &mut Vec<PullCandidate>, cand: PullCandidate) {
    if !out.iter().any(|c| c.model_name == cand.model_name) {
        out.push(cand);
    }
}

/// Disk-space shortfall for required pulls (guide error block fields).
#[derive(Debug, Clone, PartialEq)]
pub struct DiskShortfall {
    pub required_gb: f32,
    pub available_gb: f32,
    pub shortfall_gb: f32,
    /// (model, estimated GB) per required candidate, in queue order.
    pub required: Vec<(String, f32)>,
}

/// Fail when known free space cannot cover the required candidates.
/// `free_bytes: None` (unknown) proceeds — the check is best-effort.
pub fn check_disk(
    candidates: &[PullCandidate],
    free_bytes: Option<u64>,
) -> Result<(), DiskShortfall> {
    let required: Vec<&PullCandidate> = candidates.iter().filter(|c| c.is_required).collect();
    let needed_gb: f32 = required.iter().map(|c| c.estimated_size_gb).sum();
    let Some(free) = free_bytes else {
        return Ok(());
    };
    let available_gb = free as f32 / 1_000_000_000.0;
    if available_gb >= needed_gb {
        return Ok(());
    }
    Err(DiskShortfall {
        required_gb: needed_gb,
        available_gb,
        shortfall_gb: needed_gb - available_gb,
        required: required
            .iter()
            .map(|c| (c.model_name.clone(), c.estimated_size_gb))
            .collect(),
    })
}

/// Ollama's model directory: `$OLLAMA_MODELS`, else `~/.ollama/models`.
pub fn ollama_models_dir() -> PathBuf {
    if let Ok(dir) = std::env::var("OLLAMA_MODELS") {
        if !dir.trim().is_empty() {
            return PathBuf::from(dir);
        }
    }
    let home = std::env::var_os("USERPROFILE")
        .filter(|v| !v.is_empty())
        .or_else(|| std::env::var_os("HOME").filter(|v| !v.is_empty()));
    match home {
        Some(home) => PathBuf::from(home).join(".ollama").join("models"),
        None => PathBuf::from(".ollama").join("models"),
    }
}

/// Free bytes on the filesystem holding the Ollama models directory
/// (nearest existing ancestor), or `None` when unknown.
pub fn free_space_for_models() -> Option<u64> {
    let mut dir = ollama_models_dir();
    loop {
        if dir.exists() {
            return free_bytes_at(&dir);
        }
        dir = dir.parent()?.to_path_buf();
    }
}

#[cfg(windows)]
fn free_bytes_at(path: &Path) -> Option<u64> {
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let wide: Vec<u16> = path
        .to_string_lossy()
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let mut free_for_caller: u64 = 0;
    // SAFETY: wide is NUL-terminated; out-pointers are valid and writable.
    let ok = unsafe {
        GetDiskFreeSpaceExW(
            wide.as_ptr(),
            &mut free_for_caller,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    if ok == 0 {
        None
    } else {
        Some(free_for_caller)
    }
}

#[cfg(unix)]
fn free_bytes_at(path: &Path) -> Option<u64> {
    let stats = nix::sys::statvfs::statvfs(path).ok()?;
    let blocks = u64::try_from(stats.blocks_available()).ok()?;
    let fragment = u64::try_from(stats.fragment_size()).ok()?;
    blocks.checked_mul(fragment)
}

#[cfg(not(any(windows, unix)))]
fn free_bytes_at(_path: &Path) -> Option<u64> {
    None
}

/// Hardware-aware pull recommendation for `pull_on_start = false`.
#[derive(Debug, Clone, PartialEq)]
pub struct PullRecommendation {
    /// Minimum viable single model (row tier-2 preference).
    pub minimum: String,
    /// Missing recommended tier models: (tier, name, estimated GB).
    pub tiers: Vec<(u8, String, f32)>,
    /// Configured embedding model when missing.
    pub embedding: Option<String>,
    /// Smallest row preference (tier-1) — the quick-start command.
    pub quick_start: String,
}

pub fn build_recommendation(
    state: &OllamaState,
    config: &OllamaConfig,
    profile: &HardwareProfile,
) -> PullRecommendation {
    let (t1, t2, t3) = row_params(profile);
    let present = |name: &str| {
        let normalized = normalize_config_name(name);
        state.models.iter().any(|m| m.name == normalized)
    };
    let mut tiers: Vec<(u8, String, f32)> = Vec::new();
    for (tier, params) in [(1u8, t1), (2, t2), (3, t3)] {
        // A config-pinned tier model replaces the row preference: the
        // recommendation must name the pinned (missing) model.
        let pinned = match tier {
            1 => &config.tier1_model,
            2 => &config.tier2_model,
            _ => &config.tier3_model,
        };
        let name = match pinned {
            Some(n) if !n.trim().is_empty() => normalize_config_name(n),
            _ => ladder_name(params),
        };
        // One entry per tier even when tiers share a model (48GB row:
        // tier2 and tier3 both prefer 32b) — the guide lists per-tier.
        if !present(&name) {
            let gb = estimated_size_gb(&name);
            tiers.push((tier, name, gb));
        }
    }
    let embedding_name = normalize_config_name(&config.embedding_model);
    let embedding = if state.embedding_models.iter().any(|m| m == &embedding_name)
        || config.embedding_model.trim().is_empty()
    {
        None
    } else {
        Some(embedding_name)
    };
    PullRecommendation {
        minimum: ladder_name(t2),
        tiers,
        embedding,
        quick_start: ladder_name(t1),
    }
}

/// Recommended model names for a hardware profile (tier set +
/// configured embedding model), for `agent config init` reporting.
pub fn recommended_model_names(profile: &HardwareProfile, embedding_model: &str) -> Vec<String> {
    let (t1, t2, t3) = row_params(profile);
    let mut names: Vec<String> = Vec::new();
    for params in [t1, t2, t3] {
        let name = ladder_name(params);
        if !names.contains(&name) {
            names.push(name);
        }
    }
    if !embedding_model.trim().is_empty() {
        names.push(normalize_config_name(embedding_model));
    }
    names
}

/// Comment block for `agent config init` describing pull_on_start
/// state (guide variants): no models found / partial / complete.
/// Pure text builder so the variants are unit-testable (T15).
pub fn init_pull_comment(found_models: &[String], missing_recommended: &[String]) -> String {
    if missing_recommended.is_empty() {
        "# All recommended models available. pull_on_start is not needed.\n".to_string()
    } else if found_models.is_empty() {
        format!(
            "# No models currently available in Ollama.\n\
             # To automatically pull required models at session start:\n\
             # (Requires internet connection. Models are ~1-20 GB each.)\n\
             # Missing recommended: {}\n\
             # Set pull_on_start = true in the [ollama] section above.\n",
            missing_recommended.join(", ")
        )
    } else {
        format!(
            "# Found models: {}\n\
             # Missing recommended: {}\n\
             # To pull missing models automatically at session start, set\n\
             # pull_on_start = true in the [ollama] section above.\n",
            found_models.join(", "),
            missing_recommended.join(", ")
        )
    }
}
