//! Setup helpers extracted from `resume_run` (sub-phase 3.8):
//! Ollama health/tier gate and tool-dispatcher construction
//! for resumed sessions, mirroring the fresh-run setup.

use std::path::Path;
use std::sync::Arc;

use agent_core::config::Config;
use agent_core::db;
use agent_core::trace::Tracer;
use agent_core::types::{AgentError, SessionId};
use knowledge::gcd::{GcdBudgets, GcdLayer};
use knowledge::hybrid::HybridSearcher;
use knowledge::readcache::ReadCache;
use session::ollama::tiers::TierAssignment;
use session::ollama::OllamaState;
use session::toolcall::tools::{real_registry, ToolServices};
use session::toolcall::{stub_registry, ConfirmationPolicy, Dispatcher};

use crate::output::Output;

/// Health check + tier assignment for resume, mirroring the
/// fresh-run gate (pull included) without session creation.
pub(super) fn setup_assignment(
    config: &Config,
    output: &Output,
) -> Result<(OllamaState, TierAssignment), AgentError> {
    // Health check + tiers (mirrors the fresh-run gate, leaner:
    // no session-creation side effects to roll back).
    let mut ollama_state = session::run_health_check(
        &config.ollama.host,
        session::ollama::check::VERSION_TIMEOUT,
        session::ollama::check::TAGS_TIMEOUT,
        &config.ollama,
    );
    for warning in &ollama_state.warnings {
        output.warn(warning);
    }
    if matches!(
        ollama_state.capability,
        session::ollama::OllamaCapability::Unavailable
    ) {
        output.line(&session::ollama::messages::fatal_message(&ollama_state));
        return Err(AgentError::Ollama {
            message: "Ollama is unavailable; see guidance above".to_string(),
            model: None,
            status_code: None,
        });
    }
    let mut tier_assignment =
        session::ollama::tiers::detect_and_assign(&ollama_state, &config.ollama).ok();
    if tier_assignment.is_none() && config.ollama.pull_on_start {
        use session::ollama::pull::ensure::EnsureOutcome;
        let profile = session::ollama::hardware::detect_hardware();
        let opts = session::ollama::pull::executor::PullOptions::new(config.ollama.host.clone());
        match session::ollama::pull::ensure::ensure_models(
            &ollama_state,
            None,
            &config.ollama,
            &profile,
            &opts,
            session::ollama::pull::free_space_for_models(),
        ) {
            EnsureOutcome::Cancelled => {
                return Err(AgentError::Interrupted {
                    checkpoint_exists: false,
                });
            }
            EnsureOutcome::DiskShortfall { shortfall } => {
                output.line(&session::ollama::messages::disk_shortfall(&shortfall));
                return Err(AgentError::Ollama {
                    message: "Insufficient disk space for required model pulls; see guidance above"
                        .to_string(),
                    model: None,
                    status_code: None,
                });
            }
            EnsureOutcome::RequiredFailed {
                model,
                error,
                attempts,
            } => {
                output.line(&session::ollama::messages::pull_failed(
                    &model, &error, attempts, None,
                ));
                return Err(AgentError::Ollama {
                    message: format!("Required model pull failed: {model}"),
                    model: Some(model),
                    status_code: None,
                });
            }
            EnsureOutcome::RecommendationOnly { recommendation } => {
                output.line(&session::ollama::messages::pull_recommendation(
                    &recommendation,
                ));
                return Err(AgentError::Ollama {
                    message: "Required models are missing; see pull recommendations above"
                        .to_string(),
                    model: None,
                    status_code: None,
                });
            }
            EnsureOutcome::Ready { state, assignment }
            | EnsureOutcome::ReadyWithRecommendation {
                state, assignment, ..
            }
            | EnsureOutcome::PulledAndReady {
                state, assignment, ..
            } => {
                ollama_state = state;
                tier_assignment = Some(assignment);
            }
        }
    }
    let tier_assignment = tier_assignment.ok_or_else(|| AgentError::Ollama {
        message: "Tier assignment failed; see guidance above".to_string(),
        model: None,
        status_code: None,
    })?;
    if !tier_assignment.usable {
        output.line(&session::ollama::messages::unusable_assignment(
            &tier_assignment,
        ));
        return Err(AgentError::Ollama {
            message: "No viable model configuration for this hardware; see guidance above"
                .to_string(),
            model: None,
            status_code: None,
        });
    }

    Ok((ollama_state, tier_assignment))
}

/// Build the tool dispatcher for a resumed session (real
/// registry over the shared project DB; stub fallback).
pub(super) fn build_tool_dispatcher(
    root: &Path,
    session_id: SessionId,
    config: &Config,
    tracer: &Arc<Tracer>,
    policy: Option<Arc<dyn ConfirmationPolicy>>,
    preflight_gate: &Arc<session::pha::sim::PreflightGate>,
) -> Dispatcher {
    let root = root.to_path_buf();
    let tool_services = (|| {
        let (registry_conn, _db_path) = db::open_project(&root).ok()?;
        let registry = Arc::new(std::sync::Mutex::new(registry_conn));
        let cache = {
            let guard = registry.lock().unwrap_or_else(|p| p.into_inner());
            Arc::new(ReadCache::new(&guard, &session_id.to_string(), &root).ok()?)
        };
        let budgets = GcdBudgets::from_config(&config.knowledge);
        let gcd = Arc::new(GcdLayer::new(
            root.to_path_buf(),
            Some(Arc::clone(&cache)),
            GcdBudgets::from_config(&config.knowledge),
        ));
        let search_service = {
            let guard = registry.lock().unwrap_or_else(|p| p.into_inner());
            knowledge::search::SearchService::open_or_create(
                &root.join(agent_core::config::SEARCH_INDEX_REL_PATH),
                &guard,
            )
            .ok()
            .map(|(service, _created)| service)
        };
        let searcher = Arc::new(
            HybridSearcher::new(
                search_service,
                None,
                config.knowledge.rrf_k,
                config.knowledge.community_coherence_bonus,
            )
            .with_root(root.to_path_buf())
            .with_read_cache(Arc::clone(&cache))
            .with_gcd(Arc::clone(&gcd)),
        );
        let services = ToolServices {
            conn: Arc::clone(&registry),
            gcd,
            read_cache: cache,
            searcher,
            file_max_tokens: budgets.file,
            preflight_gate: Arc::clone(preflight_gate),
        };
        Some((services, registry))
    })();
    let dispatcher = match tool_services {
        Some((services, registry)) => {
            let read_cache = Arc::clone(&services.read_cache);
            let mut dispatcher = Dispatcher::with_dde_defaults(
                real_registry(services),
                Arc::clone(tracer),
                registry,
                config.security.ci_mode_tier2_default == "allow",
            );
            dispatcher.set_read_cache(read_cache);
            dispatcher
        }
        None => {
            log::warn!("real tool services unavailable; stub registry in use");
            Dispatcher::with_mvp_defaults(
                stub_registry(),
                Arc::clone(tracer),
                config.security.ci_mode_tier2_default == "allow",
            )
        }
    };

    match policy {
        Some(policy) => dispatcher.with_confirmation_policy(policy),
        None => dispatcher,
    }
}
