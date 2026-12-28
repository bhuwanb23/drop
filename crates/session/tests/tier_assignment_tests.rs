#![allow(clippy::unwrap_used, clippy::panic, clippy::expect_used)]
//! Guide tests 4–13 for tier assignment (sub-phase 2.2) over synthetic
//! `OllamaState` + `HardwareProfile` inputs (no HTTP, no real hardware).
//!
//! Guide test 5 adaptation: the guide's expectation (T2=qwen2.5-coder:32b on
//! a 24GB profile) conflates the 48GB row's preference list with the 24GB
//! row. The tier TABLE is the single source of truth (guide test 4), so on
//! the 20000 MB row T2's first preference is 14b; T1 still lands on 14b via
//! fallback and T3 on 32b, matching the guide's T1/T3 expectations.

use agent_core::config::OllamaConfig;
use session::ollama::hardware::{HardwareProfile, InferenceDevice};
use session::ollama::tiers::{assign_tiers, TierAssignmentError, TierQuality, TierWarning};
use session::ollama::{messages, OllamaCapability, OllamaModel, OllamaState};

fn generative(name: &str, params: f32) -> OllamaModel {
    OllamaModel {
        name: name.to_string(),
        family: name.split(':').next().unwrap_or_default().to_string(),
        parameter_count_billions: params,
        quantization: "Q4_K_M".to_string(),
        size_bytes: (params * 0.6 * 1_073_741_824.0) as u64,
        is_embedding_model: false,
        is_reasoning_model: name.contains("r1"),
    }
}

fn embedding() -> OllamaModel {
    OllamaModel {
        name: "nomic-embed-text:latest".to_string(),
        family: "nomic".to_string(),
        parameter_count_billions: 0.137,
        quantization: "F16".to_string(),
        size_bytes: 274_302_450,
        is_embedding_model: true,
        is_reasoning_model: false,
    }
}

fn state(models: Vec<OllamaModel>) -> OllamaState {
    let embedding_models = models
        .iter()
        .filter(|m| m.is_embedding_model)
        .map(|m| m.name.clone())
        .collect();
    let generative_models = models
        .iter()
        .filter(|m| !m.is_embedding_model)
        .map(|m| m.name.clone())
        .collect();
    OllamaState {
        reachable: true,
        version: Some("0.17.3".to_string()),
        version_adequate: true,
        host: "http://localhost:11434".to_string(),
        models,
        embedding_models,
        generative_models,
        capability: OllamaCapability::FullCapability,
        failure_reason: None,
        check_duration_ms: 1,
        missing_required_models: Vec::new(),
        warnings: Vec::new(),
    }
}

fn full_set() -> Vec<OllamaModel> {
    vec![
        generative("qwen2.5-coder:32b", 32.0),
        generative("qwen2.5-coder:14b", 14.0),
        generative("qwen2.5-coder:7b", 7.0),
        generative("qwen2.5-coder:3b", 3.0),
        generative("qwen2.5-coder:1.5b", 1.5),
        generative("deepseek-r1:32b", 32.0),
        generative("deepseek-r1:14b", 14.0),
        generative("deepseek-r1:8b", 8.0),
        embedding(),
    ]
}

fn gpu_profile(vram_mb: u64) -> HardwareProfile {
    HardwareProfile::synthetic(InferenceDevice::NvidiaGpu, vram_mb, 65_536)
}

fn cpu_profile(ram_mb: u64) -> HardwareProfile {
    HardwareProfile::synthetic(
        InferenceDevice::Cpu,
        HardwareProfile::synthetic(InferenceDevice::Cpu, 0, ram_mb).cpu_inference_budget_mb,
        ram_mb,
    )
}

fn has_warning(
    assignment: &session::ollama::tiers::TierAssignment,
    pred: impl Fn(&TierWarning) -> bool,
) -> bool {
    assignment.warnings.iter().any(pred)
}

// Guide test 4: every tier-table row at its minimum VRAM picks the row's
// preferred models (full pulled set); Row 5 collapses T1/T2; CPU bands.
#[test]
fn tier_table_all_rows() {
    let rows: [(u64, &str, &str, &str); 5] = [
        (
            48_000,
            "qwen2.5-coder:14b",
            "qwen2.5-coder:32b",
            "qwen2.5-coder:32b",
        ),
        (
            20_000,
            "qwen2.5-coder:7b",
            "qwen2.5-coder:14b",
            "qwen2.5-coder:32b",
        ),
        (
            10_000,
            "qwen2.5-coder:3b",
            "qwen2.5-coder:7b",
            "qwen2.5-coder:14b",
        ),
        (
            5_000,
            "qwen2.5-coder:1.5b",
            "qwen2.5-coder:3b",
            "qwen2.5-coder:7b",
        ),
        (
            2_000,
            "qwen2.5-coder:1.5b",
            "qwen2.5-coder:1.5b",
            "qwen2.5-coder:3b",
        ),
    ];
    for (vram, t1, t2, t3) in rows {
        let assignment = assign_tiers(
            &state(full_set()),
            &OllamaConfig::default(),
            &gpu_profile(vram),
        )
        .unwrap();
        assert_eq!(assignment.tier1_model, t1, "vram {vram} tier1");
        assert_eq!(assignment.tier2_model, t2, "vram {vram} tier2");
        assert_eq!(assignment.tier3_model, t3, "vram {vram} tier3");
        assert!(assignment.usable, "vram {vram} usable");
    }

    // CPU Row 6, 16GB budget (36GB RAM): 7B/3B/1.5B progression.
    let assignment = assign_tiers(
        &state(full_set()),
        &OllamaConfig::default(),
        &cpu_profile(36_864),
    )
    .unwrap();
    assert_eq!(assignment.tier3_model, "qwen2.5-coder:7b");
    assert!(has_warning(&assignment, |w| matches!(
        w,
        TierWarning::CpuInferenceActive
    )));

    // CPU Row 6, 3GB RAM: budget < 4GB -> unusable.
    let assignment = assign_tiers(
        &state(full_set()),
        &OllamaConfig::default(),
        &cpu_profile(3_072),
    )
    .unwrap();
    assert!(!assignment.usable);
    assert_eq!(assignment.tier_quality, TierQuality::Unusable);
}

// Guide test 5 (adapted, see module doc): 24GB row, only 32b+14b pulled.
#[test]
fn availability_matching_preferred() {
    let models = vec![
        generative("qwen2.5-coder:32b", 32.0),
        generative("qwen2.5-coder:14b", 14.0),
        embedding(),
    ];
    let assignment = assign_tiers(
        &state(models),
        &OllamaConfig::default(),
        &gpu_profile(24_000),
    )
    .unwrap();
    assert_eq!(assignment.tier3_model, "qwen2.5-coder:32b");
    assert_eq!(assignment.tier2_model, "qwen2.5-coder:14b"); // 24GB-row first preference
    assert_eq!(assignment.tier1_model, "qwen2.5-coder:14b"); // fallback smallest
}

// Guide test 6: only gemma2:9b pulled on a 48GB profile -> fallback for all
// tiers, three NonRecommendedModel warnings, Degraded.
#[test]
fn fallback_non_recommended() {
    let models = vec![generative("gemma2:9b", 9.0), embedding()];
    let assignment = assign_tiers(
        &state(models),
        &OllamaConfig::default(),
        &gpu_profile(48_000),
    )
    .unwrap();
    assert_eq!(assignment.tier1_model, "gemma2:9b");
    assert_eq!(assignment.tier2_model, "gemma2:9b");
    assert_eq!(assignment.tier3_model, "gemma2:9b");
    let non_recommended = assignment
        .warnings
        .iter()
        .filter(|w| matches!(w, TierWarning::NonRecommendedModel { .. }))
        .count();
    assert_eq!(non_recommended, 3);
    assert_eq!(assignment.tier_quality, TierQuality::Degraded);
}

// Guide test 7: quantization-suffixed tag fuzzy-matches the 14b preference.
#[test]
fn fuzzy_name_matching() {
    let models = vec![
        generative("qwen2.5-coder:14b-instruct-q4_K_M", 14.0),
        embedding(),
    ];
    let assignment = assign_tiers(
        &state(models),
        &OllamaConfig::default(),
        &gpu_profile(10_000),
    )
    .unwrap();
    assert_eq!(assignment.tier3_model, "qwen2.5-coder:14b-instruct-q4_K_M");
}

// Guide test 8: explicit tier3 override wins over auto-detection.
#[test]
fn config_override_applied() {
    let config = OllamaConfig {
        tier3_model: Some("qwen2.5-coder:14b".to_string()),
        ..OllamaConfig::default()
    };
    let assignment = assign_tiers(&state(full_set()), &config, &gpu_profile(20_000)).unwrap();
    assert_eq!(assignment.tier3_model, "qwen2.5-coder:14b");
    assert_eq!(assignment.tier1_model, "qwen2.5-coder:7b"); // auto-detected
}

// Guide test 9: override naming an unpulled model is a hard error with the
// actionable pull command in the message.
#[test]
fn config_override_validation_failure() {
    let config = OllamaConfig {
        tier3_model: Some("qwen2.5-coder:32b".to_string()),
        ..OllamaConfig::default()
    };
    let models = vec![generative("qwen2.5-coder:7b", 7.0), embedding()];
    let err = assign_tiers(&state(models), &config, &gpu_profile(20_000)).unwrap_err();
    let TierAssignmentError::OverrideUnavailable {
        tier_label,
        model,
        available_generative,
    } = &err
    else {
        panic!("expected OverrideUnavailable, got {err:?}");
    };
    assert_eq!(tier_label, "tier3_model");
    assert_eq!(model, "qwen2.5-coder:32b");
    assert!(available_generative.contains(&"qwen2.5-coder:7b".to_string()));
    let text = messages::assignment_error(&err);
    assert!(
        text.contains("ollama pull qwen2.5-coder:32b"),
        "text:\n{text}"
    );
    assert!(text.contains("tier3_model"), "text:\n{text}");
}

// Guide test 10: reasoning selection + reservation from main tiers.
#[test]
fn reasoning_model_selection() {
    let models = vec![
        generative("deepseek-r1:14b", 14.0),
        generative("qwen2.5-coder:14b", 14.0),
        generative("qwen2.5-coder:7b", 7.0),
        embedding(),
    ];
    let assignment = assign_tiers(
        &state(models),
        &OllamaConfig::default(),
        &gpu_profile(20_000),
    )
    .unwrap();
    assert_eq!(
        assignment.reasoning_model.as_deref(),
        Some("deepseek-r1:14b")
    );
    assert_ne!(assignment.tier1_model, "deepseek-r1:14b");
    assert_ne!(assignment.tier2_model, "deepseek-r1:14b");
    assert_ne!(assignment.tier3_model, "deepseek-r1:14b");

    // No deepseek pulled: reasoning slot falls back to the largest coder.
    let models = vec![generative("qwen2.5-coder:14b", 14.0), embedding()];
    let assignment = assign_tiers(
        &state(models),
        &OllamaConfig::default(),
        &gpu_profile(20_000),
    )
    .unwrap();
    assert_eq!(
        assignment.reasoning_model.as_deref(),
        Some("qwen2.5-coder:14b")
    );
    assert!(has_warning(&assignment, |w| matches!(
        w,
        TierWarning::NoReasoningModel
    )));
}

// Guide test 11: selected model larger than available VRAM -> LowVramModel.
#[test]
fn vram_validation_warning() {
    let models = vec![generative("qwen2.5-coder:14b", 14.0), embedding()];
    let assignment = assign_tiers(
        &state(models),
        &OllamaConfig::default(),
        &gpu_profile(6_000),
    )
    .unwrap();
    assert!(has_warning(&assignment, |w| matches!(
        w,
        TierWarning::LowVramModel { tier: 3, .. }
    )));
}

// Guide test 12: all tiers pinned to one model -> single-model mode, valid.
#[test]
fn single_model_mode() {
    let config = OllamaConfig {
        tier1_model: Some("qwen2.5-coder:7b".to_string()),
        tier2_model: Some("qwen2.5-coder:7b".to_string()),
        tier3_model: Some("qwen2.5-coder:7b".to_string()),
        ..OllamaConfig::default()
    };
    let models = vec![generative("qwen2.5-coder:7b", 7.0), embedding()];
    let assignment = assign_tiers(&state(models), &config, &gpu_profile(20_000)).unwrap();
    assert!(assignment.same_model_all_tiers);
    assert!(assignment.usable);
    assert!(has_warning(&assignment, |w| matches!(
        w,
        TierWarning::SingleModelAllTiers
    )));
}

// Guide test 13: static context-window table drives tier context fields.
#[test]
fn context_window_extraction() {
    let models = vec![generative("qwen2.5-coder:14b", 14.0), embedding()];
    let assignment = assign_tiers(
        &state(models),
        &OllamaConfig::default(),
        &gpu_profile(20_000),
    )
    .unwrap();
    assert_eq!(assignment.tier3_model, "qwen2.5-coder:14b");
    assert_eq!(assignment.context_window_tier3, 131_072);

    let models = vec![generative("gemma2:9b", 9.0), embedding()];
    let assignment = assign_tiers(
        &state(models),
        &OllamaConfig::default(),
        &gpu_profile(20_000),
    )
    .unwrap();
    assert_eq!(assignment.tier3_model, "gemma2:9b");
    assert_eq!(assignment.context_window_tier3, 8_192);
}
