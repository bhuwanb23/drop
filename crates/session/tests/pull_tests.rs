#![allow(clippy::unwrap_used, clippy::panic, clippy::expect_used)]
//! Guide tests 1, 3, 4 (pure part), 13, 14, 15, 16 (evaluator part)
//! for pull-on-start (sub-phase 2.7): candidate evaluation, disk
//! pre-check math, recommendation content per hardware tier, and
//! config-init comment variants. The streaming executor and
//! orchestrator end-to-end tests live in `pull_executor_tests.rs`.

mod common;

use common::test_config;
use session::ollama::hardware::{HardwareProfile, InferenceDevice};
use session::ollama::messages;
use session::ollama::pull::ensure::{ensure_models, EnsureOutcome};
use session::ollama::pull::executor::PullOptions;
use session::ollama::pull::{
    build_recommendation, check_disk, evaluate, init_pull_comment, PullCandidate, PullReason,
};
use session::ollama::tiers::assign_tiers;
use session::ollama::{OllamaCapability, OllamaModel, OllamaState};

fn model(name: &str, params: f32, embedding: bool) -> OllamaModel {
    OllamaModel {
        name: name.to_string(),
        family: if embedding {
            "nomic".to_string()
        } else {
            "qwen2.5-coder".to_string()
        },
        parameter_count_billions: params,
        quantization: "Q4_K_M".to_string(),
        size_bytes: 0,
        is_embedding_model: embedding,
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
        host: "http://127.0.0.1:11434".to_string(),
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

fn profile(vram_mb: u64) -> HardwareProfile {
    HardwareProfile::synthetic(InferenceDevice::NvidiaGpu, vram_mb, 32_768)
}

fn full_state() -> OllamaState {
    state(vec![
        model("qwen2.5-coder:3b", 3.0, false),
        model("qwen2.5-coder:7b", 7.0, false),
        model("qwen2.5-coder:14b", 14.0, false),
        model("nomic-embed-text:latest", 0.137, true),
    ])
}

/// T1 — no pull needed: everything the assignment needs is present,
/// evaluation is empty and ensure_models is Ready with no network use.
#[test]
fn t1_no_pull_needed() {
    let config = test_config().ollama;
    let profile = profile(16_384);
    let state = full_state();
    let assignment = assign_tiers(&state, &config, &profile).unwrap();
    assert!(evaluate(&state, &config, &profile, Some(&assignment)).is_empty());
    let opts = PullOptions::new("http://127.0.0.1:1");
    let outcome = ensure_models(&state, Some(&assignment), &config, &profile, &opts, None);
    assert!(matches!(outcome, EnsureOutcome::Ready { .. }));
}

/// T2 (evaluator part) — explicitly configured tier3 model missing.
#[test]
fn t2_config_model_missing_candidate() {
    let mut config = test_config().ollama;
    config.tier3_model = Some("qwen2.5-coder:32b".to_string());
    let state = state(vec![
        model("qwen2.5-coder:7b", 7.0, false),
        model("nomic-embed-text:latest", 0.137, true),
    ]);
    let profile = profile(24_576);
    let candidates = evaluate(&state, &config, &profile, None);
    let cand = candidates
        .iter()
        .find(|c| c.model_name == "qwen2.5-coder:32b")
        .expect("32b candidate");
    assert_eq!(cand.pull_reason, PullReason::RequiredByConfig);
    assert!(cand.is_required);
    assert_eq!(cand.would_serve_tier, Some(3));
}

/// T3 — pull_on_start=false with no models: RecommendationOnly with
/// minimum, tier-set, and embedding commands.
#[test]
fn t3_recommendation_only_when_pull_disabled() {
    let config = test_config().ollama;
    assert!(!config.pull_on_start);
    let state = state(vec![]);
    let profile = profile(16_384);
    let opts = PullOptions::new("http://127.0.0.1:1");
    let outcome = ensure_models(&state, None, &config, &profile, &opts, None);
    let EnsureOutcome::RecommendationOnly { recommendation } = outcome else {
        panic!("expected RecommendationOnly, got {outcome:?}");
    };
    let text = messages::pull_recommendation(&recommendation);
    assert!(text.contains("ollama pull qwen2.5-coder:7b"), "{text}");
    assert!(text.contains("ollama pull qwen2.5-coder:14b"), "{text}");
    assert!(text.contains("ollama pull nomic-embed-text"), "{text}");
    assert!(text.contains("QUICK START"), "{text}");
}

/// T4 (pure part) — disk shortfall math and error block contents.
#[test]
fn t4_disk_shortfall_math() {
    let candidates = vec![
        PullCandidate {
            model_name: "qwen2.5-coder:14b".to_string(),
            pull_reason: PullReason::RequiredByConfig,
            is_required: true,
            estimated_size_gb: 9.0,
            would_serve_tier: Some(3),
            priority: 1,
        },
        PullCandidate {
            model_name: "qwen2.5-coder:7b".to_string(),
            pull_reason: PullReason::RequiredByConfig,
            is_required: true,
            estimated_size_gb: 4.7,
            would_serve_tier: Some(2),
            priority: 1,
        },
    ];
    let shortfall = check_disk(&candidates, Some(12_000_000_000)).unwrap_err();
    assert!((shortfall.required_gb - 13.7).abs() < 0.01);
    assert!((shortfall.available_gb - 12.0).abs() < 0.01);
    assert!((shortfall.shortfall_gb - 1.7).abs() < 0.01);
    assert_eq!(shortfall.required.len(), 2);
    assert!(check_disk(&candidates, Some(14_000_000_000)).is_ok());
    assert!(check_disk(&candidates, None).is_ok());

    let text = messages::disk_shortfall(&shortfall);
    assert!(text.contains("Insufficient disk space"), "{text}");
    assert!(text.contains("ollama pull qwen2.5-coder:3b"), "{text}");
}

/// T13 — queue ordering: required first (size ascending within rank),
/// then recommended hardware, embedding last.
#[test]
fn t13_queue_ordering() {
    let profile = profile(16_384);
    let state = state(vec![model("qwen2.5-coder:3b", 3.0, false)]);
    let base = test_config().ollama;
    let collapsed = assign_tiers(&state, &base, &profile).unwrap();
    assert!(collapsed.same_model_all_tiers);
    let mut config = base;
    config.tier1_model = Some("qwen2.5-coder:14b".to_string());
    config.tier3_model = Some("qwen2.5-coder:32b".to_string());
    let candidates = evaluate(&state, &config, &profile, Some(&collapsed));
    let names: Vec<&str> = candidates.iter().map(|c| c.model_name.as_str()).collect();
    assert_eq!(
        names,
        vec![
            "qwen2.5-coder:14b",
            "qwen2.5-coder:32b",
            "qwen2.5-coder:7b",
            "nomic-embed-text:latest"
        ]
    );
    let priorities: Vec<u8> = candidates.iter().map(|c| c.priority).collect();
    assert_eq!(priorities, vec![1, 1, 3, 4]);
}

/// T14 — recommendation content per hardware tier.
#[test]
fn t14_recommendation_per_hardware_tier() {
    let config = test_config().ollama;
    let state = state(vec![]);
    for (vram_mb, expected_t3) in [
        (8_192u64, "qwen2.5-coder:7b"),
        (16_384, "qwen2.5-coder:14b"),
        (24_576, "qwen2.5-coder:32b"),
        (49_152, "qwen2.5-coder:32b"),
    ] {
        let profile = profile(vram_mb);
        let rec = build_recommendation(&state, &config, &profile);
        assert!(
            rec.tiers
                .iter()
                .any(|(tier, name, _)| *tier == 3 && name == expected_t3),
            "vram {vram_mb}: expected tier3 {expected_t3}, got {:?}",
            rec.tiers
        );
        assert!(!rec.minimum.is_empty());
        assert_eq!(rec.embedding.as_deref(), Some("nomic-embed-text:latest"));
    }
}

/// T15 — config-init pull_on_start comment variants.
#[test]
fn t15_init_pull_comment_variants() {
    let none_found = init_pull_comment(&[], &["qwen2.5-coder:7b".to_string()]);
    assert!(
        none_found.contains("No models currently available"),
        "{none_found}"
    );
    assert!(none_found.contains("qwen2.5-coder:7b"), "{none_found}");

    let partial = init_pull_comment(
        &["qwen2.5-coder:7b".to_string()],
        &["qwen2.5-coder:14b".to_string()],
    );
    assert!(
        partial.contains("Found models: qwen2.5-coder:7b"),
        "{partial}"
    );
    assert!(
        partial.contains("Missing recommended: qwen2.5-coder:14b"),
        "{partial}"
    );

    let complete = init_pull_comment(&["qwen2.5-coder:7b".to_string()], &[]);
    assert!(
        complete.contains("All recommended models available"),
        "{complete}"
    );
}

/// T16 (evaluator part) — resumed-session config whose tier2 model was
/// removed from Ollama since: still detected as required candidate.
#[test]
fn t16_resume_required_model_detected() {
    let mut config = test_config().ollama;
    config.pull_on_start = true;
    config.tier2_model = Some("qwen2.5-coder:14b".to_string());
    let state = state(vec![
        model("qwen2.5-coder:7b", 7.0, false),
        model("nomic-embed-text:latest", 0.137, true),
    ]);
    let profile = profile(16_384);
    let candidates = evaluate(&state, &config, &profile, None);
    let cand = candidates
        .iter()
        .find(|c| c.model_name == "qwen2.5-coder:14b")
        .expect("resumed-session model candidate");
    assert!(cand.is_required);
    assert_eq!(cand.would_serve_tier, Some(2));
}
