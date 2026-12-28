#![allow(clippy::unwrap_used, clippy::panic, clippy::expect_used)]
//! Guide tests 2, 4–12, 16 (executor/orchestrator parts) for
//! pull-on-start (sub-phase 2.7) against the path-aware std mock in
//! `pull_common`: streaming state machine, layer aggregation,
//! speed/ETA, retry, cancel, parallel embedding pull, and post-pull
//! re-initialization through `ensure_models`.

mod common;
mod pull_common;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use pull_common::*;
use session::ollama::check::run_health_check;
use session::ollama::messages;
use session::ollama::pull::ensure::{ensure_models, EnsureOutcome};
use session::ollama::pull::executor::{pull_all, pull_one, PullOutcome, PullPhase, PullStatus};
use session::ollama::pull::{PullCandidate, PullReason};
use session::ollama::tiers::{assign_tiers, TierQuality};

/// T5 — NDJSON progress event parsing drives the phase machine.
#[test]
fn t5_ndjson_state_machine() {
    let mock = PullMock::spawn();
    mock.queue_script(vec![
        "{\"status\":\"pulling manifest\"}".to_string(),
        "{\"status\":\"pulling sha256:abc\",\"digest\":\"sha256:abc\",\"total\":1000000,\"completed\":0}".to_string(),
        "{\"status\":\"pulling sha256:abc\",\"digest\":\"sha256:abc\",\"total\":1000000,\"completed\":500000}".to_string(),
        "{\"status\":\"pulling sha256:abc\",\"digest\":\"sha256:abc\",\"total\":1000000,\"completed\":1000000}".to_string(),
        "{\"status\":\"verifying sha256 digest\"}".to_string(),
        "{\"status\":\"success\"}".to_string(),
    ]);
    let (sink, captured) = recording_sink();
    let opts = pull_options(&mock).with_sink(sink);
    let outcome = pull_one(&opts, "qwen2.5-coder:7b");
    assert!(matches!(
        outcome,
        PullOutcome::Success {
            bytes: 1_000_000,
            ..
        }
    ));
    let statuses = captured.lock().unwrap();
    let phases: Vec<PullPhase> = statuses.iter().map(|s| s.phase).collect();
    assert_eq!(
        phases,
        vec![
            PullPhase::Manifest,
            PullPhase::Downloading,
            PullPhase::Downloading,
            PullPhase::Downloading,
            PullPhase::Verifying,
            PullPhase::Complete,
        ]
    );
    let percents: Vec<f32> = statuses
        .iter()
        .filter(|s| s.phase == PullPhase::Downloading)
        .map(|s| s.percent)
        .collect();
    assert_eq!(percents, vec![0.0, 50.0, 100.0]);
}

/// T6 — multi-layer aggregation with interleaved layer events.
#[test]
fn t6_multi_layer_aggregation() {
    let mock = PullMock::spawn();
    let (a_total, b_total) = (5_000_000_000u64, 4_000_000_000u64);
    let ev = |digest: &str, total: u64, completed: u64| {
        format!(
            "{{\"status\":\"pulling {digest}\",\"digest\":\"{digest}\",\"total\":{total},\"completed\":{completed}}}"
        )
    };
    mock.queue_script(vec![
        "{\"status\":\"pulling manifest\"}".to_string(),
        ev("sha256:aaa", a_total, 0),
        ev("sha256:bbb", b_total, 0),
        ev("sha256:aaa", a_total, a_total / 4),
        ev("sha256:bbb", b_total, b_total / 2),
        ev("sha256:bbb", b_total, b_total),
        ev("sha256:aaa", a_total, a_total * 3 / 4),
        ev("sha256:aaa", a_total, a_total),
        "{\"status\":\"verifying sha256 digest\"}".to_string(),
        "{\"status\":\"success\"}".to_string(),
    ]);
    let (sink, captured) = recording_sink();
    let opts = pull_options(&mock).with_sink(sink);
    let outcome = pull_one(&opts, "qwen2.5-coder:14b");
    assert!(outcome.is_success());
    let statuses = captured.lock().unwrap();
    let last = statuses.last().unwrap();
    assert_eq!(last.total_bytes, a_total + b_total);
    assert_eq!(last.percent, 100.0);
    assert_eq!(last.layers_done, 2);
    assert!(statuses
        .iter()
        .any(|s| s.layers_total == 2 && s.layers_done == 0));
    assert!(statuses
        .iter()
        .any(|s| s.layers_total == 2 && s.layers_done == 1));
    let percents: Vec<f32> = statuses.iter().map(|s| s.percent).collect();
    assert!(percents.windows(2).all(|w| w[1] >= w[0]));
}

/// T7 — speed estimate appears after ≥2 s of samples; ETA consistent.
#[test]
fn t7_speed_and_eta() {
    let mock = PullMock::spawn();
    mock.set_delay_ms(110);
    let total = 600_000_000u64;
    let mut lines = vec!["{\"status\":\"pulling manifest\"}".to_string()];
    for i in 0..=20u64 {
        lines.push(format!(
            "{{\"status\":\"pulling sha256:spd\",\"digest\":\"sha256:spd\",\"total\":{total},\"completed\":{}}}",
            i * 25_000_000
        ));
    }
    lines.push("{\"status\":\"verifying sha256 digest\"}".to_string());
    lines.push("{\"status\":\"success\"}".to_string());
    mock.queue_script(lines);
    let (sink, captured) = recording_sink();
    let opts = pull_options(&mock).with_sink(sink);
    let outcome = pull_one(&opts, "qwen2.5-coder:14b");
    assert!(outcome.is_success());
    let statuses = captured.lock().unwrap();
    let downloading: Vec<&PullStatus> = statuses
        .iter()
        .filter(|s| s.phase == PullPhase::Downloading)
        .collect();
    assert!(downloading.first().unwrap().speed_bps.is_none());
    let with_speed = downloading
        .iter()
        .rev()
        .find_map(|s| s.speed_bps.map(|bps| (*s, bps)))
        .expect("some status carries a speed");
    let (status, bps) = with_speed;
    assert!(bps > 1_000_000.0, "speed ~200 MB/s expected, got {bps}");
    if let Some(eta) = status.eta_secs {
        let expected = (status.total_bytes - status.downloaded_bytes) as f64 / bps;
        assert!((eta - expected).abs() / expected.max(1.0) < 0.25);
    }
}

/// T8 — two failures then success: delays 5s/30s via injected sleeper.
#[test]
fn t8_retry_then_success() {
    let mock = PullMock::spawn();
    let error_line = vec!["{\"error\":\"connection reset by peer\"}".to_string()];
    mock.queue_script(error_line.clone());
    mock.queue_script(error_line);
    mock.queue_script(ok_script(500_000));
    let (sleeper, delays) = recording_sleeper();
    let opts = pull_options(&mock).with_sleeper(sleeper);
    let outcome = pull_one(&opts, "qwen2.5-coder:14b");
    assert!(outcome.is_success());
    assert_eq!(mock.pull_hits(), 3);
    assert_eq!(
        *delays.lock().unwrap(),
        vec![Duration::from_secs(5), Duration::from_secs(30)]
    );
}

/// T9 — permanent failure after 3 attempts + manual command text.
#[test]
fn t9_permanent_failure() {
    let mock = PullMock::spawn();
    for _ in 0..3 {
        mock.queue_script(vec!["{\"error\":\"connection reset by peer\"}".to_string()]);
    }
    let (sleeper, _) = recording_sleeper();
    let opts = pull_options(&mock).with_sleeper(sleeper);
    let outcome = pull_one(&opts, "qwen2.5-coder:14b");
    assert_eq!(
        outcome,
        PullOutcome::FailedPermanently {
            model: "qwen2.5-coder:14b".to_string(),
            attempts: 3,
            last_error: "connection reset by peer".to_string(),
        }
    );
    let text = messages::pull_failed(
        "qwen2.5-coder:14b",
        "connection reset by peer",
        3,
        Some("fix bug"),
    );
    assert!(text.contains("ollama pull qwen2.5-coder:14b"), "{text}");
    assert!(text.contains("agent run \"fix bug\""), "{text}");
}

/// T10 — cancel flag honored mid-stream: outcome Cancelled.
#[test]
fn t10_cancel_mid_pull() {
    let mock = PullMock::spawn();
    mock.set_delay_ms(90);
    let cancel = Arc::new(AtomicBool::new(false));
    mock.queue_script(vec![
        "{\"status\":\"pulling manifest\"}".to_string(),
        "{\"status\":\"pulling sha256:slow\",\"digest\":\"sha256:slow\",\"total\":1000000,\"completed\":200000}".to_string(),
        "{\"status\":\"pulling sha256:slow\",\"digest\":\"sha256:slow\",\"total\":1000000,\"completed\":400000}".to_string(),
        "{\"status\":\"pulling sha256:slow\",\"digest\":\"sha256:slow\",\"total\":1000000,\"completed\":600000}".to_string(),
        "{\"status\":\"pulling sha256:slow\",\"digest\":\"sha256:slow\",\"total\":1000000,\"completed\":800000}".to_string(),
        "{\"status\":\"pulling sha256:slow\",\"digest\":\"sha256:slow\",\"total\":1000000,\"completed\":1000000}".to_string(),
        "{\"status\":\"success\"}".to_string(),
    ]);
    let flag = Arc::clone(&cancel);
    let sink: Arc<dyn Fn(&PullStatus) + Send + Sync> = Arc::new(move |status: &PullStatus| {
        if status.percent >= 60.0 {
            flag.store(true, Ordering::SeqCst);
        }
    });
    let opts = pull_options(&mock).with_sink(sink).with_cancel(cancel);
    let outcome = pull_one(&opts, "qwen2.5-coder:14b");
    assert!(
        matches!(outcome, PullOutcome::Cancelled { .. }),
        "{outcome:?}"
    );
}

/// T11 — embedding pull runs in parallel thread, completes first.
#[test]
fn t11_embedding_parallel() {
    let mock = PullMock::spawn();
    mock.set_delay_ms(60);
    mock.script_for_model(
        "nomic-embed-text:latest",
        vec![
            "{\"status\":\"pulling manifest\"}".to_string(),
            "{\"status\":\"success\"}".to_string(),
        ],
    );
    mock.script_for_model("qwen2.5-coder:14b", ok_script(9_000_000_000));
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
            model_name: "nomic-embed-text:latest".to_string(),
            pull_reason: PullReason::RecommendedEmbedding,
            is_required: false,
            estimated_size_gb: 0.27,
            would_serve_tier: None,
            priority: 4,
        },
    ];
    let (sink, captured) = recording_sink();
    let opts = pull_options(&mock).with_sink(sink);
    let outcomes = pull_all(&opts, &candidates);
    assert_eq!(outcomes.len(), 2);
    assert!(outcomes.iter().all(|o| o.is_success()));
    let statuses = captured.lock().unwrap();
    let emb_done = statuses
        .iter()
        .position(|s| s.model.contains("nomic") && s.phase == PullPhase::Complete)
        .expect("embedding completed");
    let gen_done = statuses
        .iter()
        .position(|s| s.model.contains("14b") && s.phase == PullPhase::Complete)
        .expect("generative completed");
    assert!(emb_done < gen_done, "embedding must finish first");
}

/// T2 (orchestrator) — config tier3 override pulled, tiers re-assigned.
#[test]
fn t2_orchestrator_pulls_config_model() {
    let mock = PullMock::spawn();
    mock.set_tags(vec![
        "qwen2.5-coder:7b".to_string(),
        "nomic-embed-text:latest".to_string(),
    ]);
    let mut config = pull_config(&mock);
    config.tier3_model = Some("qwen2.5-coder:32b".to_string());
    let profile = profile(24_576);
    let state = run_health_check(
        &mock.url,
        session::ollama::check::VERSION_TIMEOUT,
        session::ollama::check::TAGS_TIMEOUT,
        &config,
    );
    let assignment = assign_tiers(&state, &config, &profile);
    assert!(assignment.is_err(), "override missing must hard-fail first");
    let opts = pull_options(&mock);
    let outcome = ensure_models(
        &state,
        None,
        &config,
        &profile,
        &opts,
        session::ollama::pull::free_space_for_models(),
    );
    let EnsureOutcome::PulledAndReady { assignment, .. } = outcome else {
        panic!("expected PulledAndReady, got {outcome:?}");
    };
    assert_eq!(assignment.tier3_model, "qwen2.5-coder:32b");
    assert!(mock.pull_hits() >= 1);
}

/// T4 (orchestrator) — disk shortfall aborts before any pull request.
#[test]
fn t4_orchestrator_disk_shortfall_no_pulls() {
    let mock = PullMock::spawn();
    mock.set_tags(vec![
        "qwen2.5-coder:7b".to_string(),
        "nomic-embed-text:latest".to_string(),
    ]);
    let mut config = pull_config(&mock);
    config.tier3_model = Some("qwen2.5-coder:32b".to_string());
    let profile = profile(24_576);
    let state = run_health_check(
        &mock.url,
        session::ollama::check::VERSION_TIMEOUT,
        session::ollama::check::TAGS_TIMEOUT,
        &config,
    );
    let opts = pull_options(&mock);
    let outcome = ensure_models(&state, None, &config, &profile, &opts, Some(5_000_000_000));
    assert!(
        matches!(outcome, EnsureOutcome::DiskShortfall { .. }),
        "{outcome:?}"
    );
    assert_eq!(mock.pull_hits(), 0);
}

/// T12 — post-pull re-initialization improves tier quality.
#[test]
fn t12_post_pull_reinitialization() {
    let mock = PullMock::spawn();
    mock.set_tags(vec![
        "qwen2.5-coder:3b".to_string(),
        "nomic-embed-text:latest".to_string(),
    ]);
    let config = pull_config(&mock);
    let profile = profile(16_384);
    let state = run_health_check(
        &mock.url,
        session::ollama::check::VERSION_TIMEOUT,
        session::ollama::check::TAGS_TIMEOUT,
        &config,
    );
    let before = assign_tiers(&state, &config, &profile).unwrap();
    assert!(before.same_model_all_tiers);
    assert_ne!(before.tier_quality, TierQuality::Optimal);
    let opts = pull_options(&mock);
    let outcome = ensure_models(
        &state,
        Some(&before),
        &config,
        &profile,
        &opts,
        session::ollama::pull::free_space_for_models(),
    );
    let EnsureOutcome::PulledAndReady { assignment, .. } = outcome else {
        panic!("expected PulledAndReady, got {outcome:?}");
    };
    assert_eq!(assignment.tier3_model, "qwen2.5-coder:14b");
    assert_eq!(assignment.tier_quality, TierQuality::Optimal);
    assert!(mock.pull_hits() >= 2);
}

/// T16 (orchestrator) — resumed-session required model pulled first.
#[test]
fn t16_resume_pulls_missing_model() {
    let mock = PullMock::spawn();
    mock.set_tags(vec![
        "qwen2.5-coder:7b".to_string(),
        "nomic-embed-text:latest".to_string(),
    ]);
    let mut config = pull_config(&mock);
    config.tier2_model = Some("qwen2.5-coder:14b".to_string());
    let profile = profile(16_384);
    let state = run_health_check(
        &mock.url,
        session::ollama::check::VERSION_TIMEOUT,
        session::ollama::check::TAGS_TIMEOUT,
        &config,
    );
    let opts = pull_options(&mock);
    let outcome = ensure_models(
        &state,
        None,
        &config,
        &profile,
        &opts,
        session::ollama::pull::free_space_for_models(),
    );
    let EnsureOutcome::PulledAndReady { assignment, .. } = outcome else {
        panic!("expected PulledAndReady, got {outcome:?}");
    };
    assert_eq!(assignment.tier2_model, "qwen2.5-coder:14b");
}
