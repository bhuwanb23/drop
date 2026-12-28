//! `ensure_models` orchestration (sub-phase 2.7): evaluate pull
//! candidates, gate on `pull_on_start` and disk space, execute pulls,
//! then re-run the health check + tier assignment and re-evaluate.
//! Pure outcome mapping for the caller (run.rs) to render/exit on.

use agent_core::config::OllamaConfig;

use super::super::check::{run_health_check, TAGS_TIMEOUT, VERSION_TIMEOUT};
use super::super::hardware::HardwareProfile;
use super::super::tiers::{assign_tiers, TierAssignment};
use super::super::OllamaState;
use super::executor::{pull_all, PullOptions, PullOutcome};
use super::{build_recommendation, check_disk, evaluate, DiskShortfall, PullRecommendation};

/// Result of the pull gate at session start.
#[derive(Debug, Clone, PartialEq)]
pub enum EnsureOutcome {
    /// Nothing to pull (or only recommended pulls unavailable and the
    /// caller continues degraded); state/assignment are final.
    Ready {
        state: OllamaState,
        assignment: TierAssignment,
    },
    /// `pull_on_start = false` with only recommended models missing:
    /// proceed, but warn with the recommendation.
    ReadyWithRecommendation {
        state: OllamaState,
        assignment: TierAssignment,
        recommendation: PullRecommendation,
    },
    /// Pulls ran and re-initialization succeeded.
    PulledAndReady {
        state: OllamaState,
        assignment: TierAssignment,
        pulled: Vec<PullOutcome>,
    },
    /// `pull_on_start = false` and required models are missing:
    /// print the recommendation and exit 1.
    RecommendationOnly { recommendation: PullRecommendation },
    /// Known free space cannot cover the required pulls (exit 1).
    DiskShortfall { shortfall: DiskShortfall },
    /// A required pull failed permanently (or is still missing after
    /// pulling); exit 1 with the manual command.
    RequiredFailed {
        model: String,
        error: String,
        attempts: u32,
    },
    /// User cancelled (Ctrl+C); exit 4.
    Cancelled,
}

fn final_assignment(
    state: &OllamaState,
    config: &OllamaConfig,
    profile: &HardwareProfile,
    fallback: Option<&TierAssignment>,
) -> Result<TierAssignment, String> {
    match assign_tiers(state, config, profile) {
        Ok(assignment) => Ok(assignment),
        Err(err) => match fallback {
            Some(previous) => Ok(previous.clone()),
            None => Err(format!("tier assignment failed: {err:?}")),
        },
    }
}

/// Run the pull gate. `assignment` is `None` when the first tier
/// assignment hard-failed (missing override / no generative models)
/// and the caller deferred the fatal exit for pulling.
/// `free_bytes` is injectable for tests; production passes
/// [`super::free_space_for_models`].
pub fn ensure_models(
    state: &OllamaState,
    assignment: Option<&TierAssignment>,
    config: &OllamaConfig,
    profile: &HardwareProfile,
    opts: &PullOptions,
    free_bytes: Option<u64>,
) -> EnsureOutcome {
    let candidates = evaluate(state, config, profile, assignment);
    if candidates.is_empty() {
        return match final_assignment(state, config, profile, assignment) {
            Ok(finala) => EnsureOutcome::Ready {
                state: state.clone(),
                assignment: finala,
            },
            Err(error) => EnsureOutcome::RequiredFailed {
                model: String::new(),
                error,
                attempts: 0,
            },
        };
    }
    let has_required = candidates.iter().any(|c| c.is_required);
    if !config.pull_on_start {
        let recommendation = build_recommendation(state, config, profile);
        if has_required {
            log::debug!(
                "pull_on_start=false and required models missing; recommending manual pulls"
            );
            return EnsureOutcome::RecommendationOnly { recommendation };
        }
        return match final_assignment(state, config, profile, assignment) {
            Ok(finala) => EnsureOutcome::ReadyWithRecommendation {
                state: state.clone(),
                assignment: finala,
                recommendation,
            },
            Err(error) => EnsureOutcome::RequiredFailed {
                model: String::new(),
                error,
                attempts: 0,
            },
        };
    }

    if let Err(shortfall) = check_disk(&candidates, free_bytes) {
        return EnsureOutcome::DiskShortfall { shortfall };
    }

    log::debug!("pulling {} model(s) at session start", candidates.len());
    let outcomes = pull_all(opts, &candidates);
    if outcomes
        .iter()
        .any(|o| matches!(o, PullOutcome::Cancelled { .. }))
        || opts.is_cancelled()
    {
        return EnsureOutcome::Cancelled;
    }
    for (cand, outcome) in candidates.iter().zip(outcomes.iter()) {
        if cand.is_required {
            if let PullOutcome::FailedPermanently {
                attempts,
                last_error,
                ..
            } = outcome
            {
                return EnsureOutcome::RequiredFailed {
                    model: cand.model_name.clone(),
                    error: last_error.clone(),
                    attempts: *attempts,
                };
            }
        }
    }

    // Post-pull re-initialization: fresh health check + tier assignment
    // (hardware profile reused — no re-probe), then re-evaluate.
    let new_state = run_health_check(&opts.host, VERSION_TIMEOUT, TAGS_TIMEOUT, config);
    let still = evaluate(&new_state, config, profile, assignment);
    if let Some(missing) = still.iter().find(|c| c.is_required) {
        return EnsureOutcome::RequiredFailed {
            model: missing.model_name.clone(),
            error: "model still not available after pull".to_string(),
            attempts: 0,
        };
    }
    match final_assignment(&new_state, config, profile, assignment) {
        Ok(finala) => EnsureOutcome::PulledAndReady {
            state: new_state,
            assignment: finala,
            pulled: outcomes,
        },
        Err(error) => EnsureOutcome::RequiredFailed {
            model: String::new(),
            error,
            attempts: 0,
        },
    }
}
