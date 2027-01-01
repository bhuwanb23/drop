use std::fs;
use std::path::PathBuf;
use std::sync::atomic::AtomicU32;
use std::sync::Arc;

use agent_core::config;
use agent_core::db;
use agent_core::trace::{create_session_with_tiers, SessionTiers, TraceEvent, Tracer};
use agent_core::types::{
    AgentError, BudgetState, BudgetTracker, CompletionVerdict, CriteriaResult, Phase, SessionStatus,
};
use clap::{Args, ValueEnum};
use knowledge::gcd::{GcdBudgets, GcdLayer};
use knowledge::hybrid::HybridSearcher;
use knowledge::readcache::ReadCache;
use rusqlite::Connection;
use session::ollama::llm::{LLMClient, TokenSinks};
use session::toolcall::tools::{real_registry, ToolServices};
use session::toolcall::{stub_registry, Dispatcher};

use crate::cli::GlobalArgs;
use crate::output::Output;

const LONG_ABOUT: &str = "Run a task in a new session, or resume a halted session.\n\n\
Without a task, interactive mode asks for one. --ci needs a task, --task-file, or --resume.\n\n\
Examples:\n  \
agent run \"fix the auth bug\"\n  \
agent --ci run --task-file task.md\n  \
agent run --resume 1b2c3d4e-0000-0000-0000-000000000000";

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum StartPhase {
    Orient,
    Plan,
    Execute,
    Verify,
}

impl From<StartPhase> for Phase {
    fn from(value: StartPhase) -> Self {
        match value {
            StartPhase::Orient => Phase::Orient,
            StartPhase::Plan => Phase::Plan,
            StartPhase::Execute => Phase::Execute,
            StartPhase::Verify => Phase::Verify,
        }
    }
}

#[derive(Debug, Args)]
#[command(long_about = LONG_ABOUT)]
pub struct RunArgs {
    /// Task description. Omit in interactive mode.
    #[arg(value_name = "TASK")]
    pub task: Option<String>,

    /// Read the task description from a plain text file.
    #[arg(long, value_name = "PATH", conflicts_with = "task")]
    pub task_file: Option<PathBuf>,

    /// Resume a halted session by id.
    #[arg(
        long,
        value_name = "SESSION_ID",
        conflicts_with_all = ["task", "task_file"]
    )]
    pub resume: Option<String>,

    /// Skip the changed-file confirmation prompt on resume.
    #[arg(long)]
    pub force: bool,

    /// Token budget for a resumed session.
    #[arg(long, value_name = "TOKENS")]
    pub budget_override: Option<u32>,

    /// Restart a resumed session from this phase.
    #[arg(long, value_enum)]
    pub restart_phase: Option<StartPhase>,

    /// Force a model tier for the whole session.
    #[arg(long, value_name = "TIER", value_parser = clap::value_parser!(u8).range(1..=3))]
    pub model_tier_override: Option<u8>,

    /// Run ORIENT and PLAN, show the plan, then stop without edits.
    #[arg(long)]
    pub dry_run: bool,

    /// Start from this phase instead of ORIENT.
    #[arg(long, value_enum)]
    pub phase: Option<StartPhase>,

    /// Limit the EXECUTE phase to N turns (1-100).
    #[arg(long, value_name = "N", value_parser = clap::value_parser!(u8).range(1..=100))]
    pub max_turns: Option<u8>,
}

pub fn execute(args: RunArgs, global: GlobalArgs) -> Result<(), AgentError> {
    let output = Output::from_global(&global);

    // Step 1: argument coherence.
    if global.ci && args.task.is_none() && args.task_file.is_none() && args.resume.is_none() {
        return Err(AgentError::Config {
            message: "--ci mode requires a task description, --task-file, or --resume".into(),
            field: Some("task".into()),
        });
    }

    // Step 2: project root was resolved in main.
    let root = &global.resolved_project_root;
    output.debug(&format!("project root: {}", root.display()));

    // Step 3: config loading.
    let loaded = config::load_project(root, cfg!(feature = "browser"), config::axe_in_path())
        .map_err(|e| AgentError::Config {
            message: e.to_string(),
            field: None,
        })?;
    for warning in &loaded.warnings {
        output.warn(warning);
    }
    output.debug(&format!(
        "config source: {}",
        loaded
            .config_path
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "defaults".into())
    ));

    // Step 4: .agent/ directories (load_project ensures them).
    // Step 5: resume a HALTED session (sub-phase 3.8).
    if let Some(session_ref) = &args.resume {
        let request = super::resume_run::ResumeRequest {
            session_ref: session_ref.clone(),
            force: args.force,
            budget_override: args.budget_override,
            restart_phase: args
                .restart_phase
                .map(Phase::from)
                .or_else(|| args.phase.map(Phase::from)),
            dry_run: args.dry_run,
            max_turns: args.max_turns,
            model_tier_override: args.model_tier_override,
        };
        return super::resume_run::execute(request, &global, &loaded.config);
    }

    let task = if let Some(path) = &args.task_file {
        let text = fs::read_to_string(path).map_err(|e| AgentError::Io {
            message: e.to_string(),
            path: Some(path.clone()),
        })?;
        let trimmed = text.trim().to_string();
        if trimmed.is_empty() {
            return Err(AgentError::Config {
                message: format!("task file is empty: {}", path.display()),
                field: Some("task_file".into()),
            });
        }
        trimmed
    } else if let Some(task) = &args.task {
        let trimmed = task.trim().to_string();
        if trimmed.is_empty() {
            return Err(AgentError::Config {
                message: "task description is empty".into(),
                field: Some("task".into()),
            });
        }
        trimmed
    } else {
        let answer = output.read_line("Task:")?;
        if answer.is_empty() {
            return Err(AgentError::Config {
                message: "task description is empty".into(),
                field: Some("task".into()),
            });
        }
        answer
    };

    let phase: Phase = args.phase.map(Phase::from).unwrap_or(Phase::Orient);
    output.debug(&format!(
        "phase={phase} dry_run={} tier_override={:?} max_turns_override={:?}",
        args.dry_run, args.model_tier_override, args.max_turns
    ));

    if args.dry_run {
        output.line(&format!(
            "Session would start for task: '{task}'. Dry run would stop after PLAN. Implementation pending Phase 3."
        ));
        return Ok(());
    }

    // Open the database and create the real session row.
    log::debug!("Opening project database for run");
    let (conn, _path) = db::open_project(root).map_err(|e| AgentError::Database {
        message: e.to_string(),
        query: None,
    })?;
    super::session_list::detect_orphans(&conn, &output);
    // Sub-phase 2.1: Ollama health check, fail-fast BEFORE session
    // creation — a fatal capability leaves no session or trace row behind
    // (documented deviation; see the 2.1 sub-phase doc). The resulting
    // state is kept for model selection in 2.2.
    let mut ollama_state = session::run_health_check(
        &loaded.config.ollama.host,
        session::ollama::check::VERSION_TIMEOUT,
        session::ollama::check::TAGS_TIMEOUT,
        &loaded.config.ollama,
    );
    for warning in &ollama_state.warnings {
        output.warn(warning);
    }
    // NoGenerative defers to the sub-phase 2.7 pull gate below (it
    // pulls when pull_on_start is set, else prints recommendations).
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
    if matches!(
        ollama_state.capability,
        session::ollama::OllamaCapability::NoEmbedding
    ) {
        output.warn(&session::ollama::messages::partial_capability(
            &ollama_state,
        ));
    }

    // Sub-phase 2.2: hardware probe + tier assignment, still pre-session.
    // Invalid explicit overrides and unusable hardware fail fast (exit 1,
    // no session created) exactly like fatal health-check outcomes.
    let mut tier_assignment =
        match session::ollama::tiers::detect_and_assign(&ollama_state, &loaded.config.ollama) {
            Ok(assignment) => Some(assignment),
            Err(err) => {
                // Sub-phase 2.7: hard failures (missing override / no
                // generative models) defer to the pull gate, which
                // pulls or recommends and then re-assigns.
                output.warn(&format!(
                    "Tier assignment incomplete ({err:?}); running pull evaluation."
                ));
                None
            }
        };

    // Sub-phase 2.7: pull gate — evaluate missing models, pull them
    // when pull_on_start is set (disk pre-check inside), otherwise
    // recommend. Post-pull, health check + tiers are re-run inside
    // ensure_models; the trace below records the final assignment.
    {
        use session::ollama::pull::ensure::EnsureOutcome;
        use session::ollama::pull::executor::{format_eta, format_speed, PullOptions, PullPhase};
        let profile = match &tier_assignment {
            Some(a) => a.hardware_profile.clone(),
            None => session::ollama::hardware::detect_hardware(),
        };
        let sink_output = Output {
            verbose: output.verbose,
            ci: output.ci,
            color: output.color,
        };
        let throttle = Arc::new(std::sync::Mutex::new((
            std::time::Instant::now(),
            None::<PullPhase>,
        )));
        let sink = Arc::new(
            move |status: &session::ollama::pull::executor::PullStatus| {
                let mut guard = match throttle.lock() {
                    Ok(g) => g,
                    Err(p) => p.into_inner(),
                };
                let phase_changed = guard.1 != Some(status.phase);
                let due = guard.0.elapsed() >= std::time::Duration::from_secs(1);
                let terminal = matches!(status.phase, PullPhase::Complete | PullPhase::Failed);
                if !(phase_changed || due || terminal) {
                    return;
                }
                guard.0 = std::time::Instant::now();
                guard.1 = Some(status.phase);
                let line = match status.phase {
                    PullPhase::Manifest => {
                        format!("Pulling {}: fetching model info...", status.model)
                    }
                    PullPhase::Downloading => {
                        let speed = status
                            .speed_bps
                            .map(format_speed)
                            .unwrap_or_else(|| "calculating...".to_string());
                        let eta = status
                            .eta_secs
                            .map(format_eta)
                            .unwrap_or_else(|| "calculating...".to_string());
                        format!(
                            "Pulling {}: {:.0}% (layer {}/{} , {}, ETA {})",
                            status.model,
                            status.percent,
                            status.layers_done,
                            status.layers_total,
                            speed,
                            eta
                        )
                    }
                    PullPhase::Verifying => {
                        format!("Pulling {}: verifying digest...", status.model)
                    }
                    PullPhase::Writing => format!("Pulling {}: writing manifest...", status.model),
                    PullPhase::Complete => format!(
                        "✓ {} pulled ({:.1} GB)",
                        status.model,
                        status.downloaded_bytes as f64 / 1_000_000_000.0
                    ),
                    PullPhase::Failed => format!("✗ {} pull failed — retrying...", status.model),
                };
                sink_output.line(&line);
            },
        );
        let opts = PullOptions::new(loaded.config.ollama.host.clone()).with_sink(sink);
        let outcome = session::ollama::pull::ensure::ensure_models(
            &ollama_state,
            tier_assignment.as_ref(),
            &loaded.config.ollama,
            &profile,
            &opts,
            session::ollama::pull::free_space_for_models(),
        );
        match outcome {
            EnsureOutcome::Ready { state, assignment } => {
                ollama_state = state;
                tier_assignment = Some(assignment);
            }
            EnsureOutcome::ReadyWithRecommendation {
                state,
                assignment,
                recommendation,
            } => {
                ollama_state = state;
                tier_assignment = Some(assignment);
                output.line(&session::ollama::messages::pull_recommendation(
                    &recommendation,
                ));
            }
            EnsureOutcome::PulledAndReady {
                state,
                assignment,
                pulled,
            } => {
                ollama_state = state;
                tier_assignment = Some(assignment);
                let ready = pulled.iter().filter(|o| o.is_success()).count();
                output.line(&format!(
                    "Pull complete — {ready} model(s) ready; tiers re-assigned."
                ));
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
                    &model,
                    &error,
                    attempts,
                    Some(&task),
                ));
                return Err(AgentError::Ollama {
                    message: format!("Required model pull failed: {model}"),
                    model: Some(model),
                    status_code: None,
                });
            }
            EnsureOutcome::Cancelled => {
                return Err(AgentError::Interrupted {
                    checkpoint_exists: false,
                });
            }
        }
    }
    let tier_assignment = match tier_assignment {
        Some(assignment) => assignment,
        None => {
            return Err(AgentError::Ollama {
                message: "Tier assignment failed; see guidance above".to_string(),
                model: None,
                status_code: None,
            });
        }
    };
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
    for warning in &tier_assignment.warnings {
        output.warn(&warning.message());
    }
    {
        let profile = &tier_assignment.hardware_profile;
        output.line(&format!(
            "Tier assignment: T1={} T2={} T3={}",
            tier_assignment.tier1_model, tier_assignment.tier2_model, tier_assignment.tier3_model
        ));
        output.line(&format!(
            "Hardware: {} ({} MB{}) | Quality: {}",
            profile.primary_inference_device.label(),
            profile.primary_inference_vram_mb,
            profile
                .primary_gpu_name
                .as_ref()
                .map(|name| format!(" {name}"))
                .unwrap_or_default(),
            tier_assignment.tier_quality.label()
        ));
    }

    // Sub-phase 3.1: orphan sweep — RUNNING sessions from dead
    // processes (>60s without update) are marked HALTED first.
    match session::pha::transitions::halt_orphan_sessions(&conn) {
        Ok(orphans) if !orphans.is_empty() => {
            output.line(&format!(
                "Recovered {} interrupted session(s) (marked HALTED): {}",
                orphans.len(),
                orphans.join(", ")
            ));
        }
        Ok(_) => {}
        Err(err) => log::warn!("orphan session sweep failed: {err}"),
    }

    let session_tiers = SessionTiers {
        tier1_model: tier_assignment.tier1_model.clone(),
        tier2_model: tier_assignment.tier2_model.clone(),
        tier3_model: tier_assignment.tier3_model.clone(),
    };
    let session =
        create_session_with_tiers(&conn, &task, root, &loaded.config, Some(&session_tiers))?;
    log::debug!("Created session {}", session.session_id);
    let channels = if global.ci {
        None
    } else {
        Some(crate::tui::channels::TuiChannels::new())
    };
    let log_tx = channels.as_ref().map(|c| c.log_sender.clone());
    let state_tx = channels.as_ref().map(|c| c.state_sender.clone());
    let tracer = Arc::new(Tracer::new(
        conn,
        session.session_id,
        log_tx,
        state_tx,
        Arc::new(AtomicU32::new(1)),
    ));

    // Sub-phase 3.9: publish phase maxima + active models for the
    // live TUI meter and the CI state sink. The tracer is created
    // before the reindex thread so its progress can be published.
    tracer.set_phase_maxes([
        u32::from(loaded.config.phases.orient_max_turns),
        u32::from(loaded.config.phases.plan_max_turns),
        u32::from(loaded.config.phases.execute_max_turns),
        u32::from(loaded.config.phases.verify_max_turns),
    ]);
    tracer.send_state(agent_core::trace::StateUpdate::ActiveModelChanged {
        tier1: tier_assignment.tier1_model.clone(),
        tier2: tier_assignment.tier2_model.clone(),
        tier3: tier_assignment.tier3_model.clone(),
        embedding: tier_assignment.embedding_model.label(),
    });

    // Sub-phase 3.9: in CI mode the tracer state sink prints
    // one-line progress (installed before any session events).
    if global.ci {
        crate::output::install_ci_state_sink(&tracer);
    }

    // Sub-phase 1.12: session-start incremental reindex on a
    // background thread (guide: parallel to ORIENT). The thread
    // owns its own connection; failures are logged, never fatal.
    // The ≤10s sync point before the first `search_code` belongs
    // to the Phase-3 tool dispatcher (documented deviation).
    // Embeddings stay off here (no Ollama probe on session start);
    // BM25-only until an explicit rebuild (see 1.12 doc).
    let reindex_root = root.clone();
    let reindex_config = loaded.config.knowledge.clone();
    let reindex_tracer = Arc::clone(&tracer);
    let _session_reindex = std::thread::spawn(move || {
        let conn = match db::open_project(&reindex_root) {
            Ok((conn, _path)) => conn,
            Err(e) => {
                log::warn!("session-start reindex: could not open database: {e}");
                return;
            }
        };
        let progress: Arc<dyn Fn(knowledge::coordinator::PipelineProgress) + Send + Sync> =
            Arc::new(move |event| {
                use knowledge::coordinator::PipelineProgress;
                match event {
                    PipelineProgress::StageProgress {
                        items_completed,
                        items_total,
                        ..
                    } => {
                        reindex_tracer.send_state(
                            agent_core::trace::StateUpdate::IndexingProgress {
                                completed: items_completed,
                                total: items_total,
                            },
                        );
                    }
                    PipelineProgress::PipelineCompleted { entities, .. } => {
                        reindex_tracer.send_state(
                            agent_core::trace::StateUpdate::IndexingComplete {
                                total_entities: entities,
                            },
                        );
                    }
                    _ => {}
                }
            });
        match knowledge::coordinator::maybe_reindex(
            &reindex_root,
            conn,
            0,
            true,
            &reindex_config,
            progress,
            None,
            Some(reindex_config.community_resolution),
        ) {
            Ok(Some(result)) => log::info!(
                "session-start reindex: {} entities from {} files",
                result.entities_extracted,
                result.files_indexed
            ),
            Ok(None) => log::debug!("session-start reindex: index already current"),
            Err(e) => log::warn!("session-start reindex failed (non-fatal): {e:?}"),
        }
    });

    let start_event = TraceEvent::SessionStarted {
        task_description: task.clone(),
        git_branch: session.git_branch.clone(),
        git_commit: session.git_commit.clone(),
        project_root: session.project_root.clone(),
        tier1_model: session.tier1_model.clone(),
        tier2_model: session.tier2_model.clone(),
        tier3_model: session.tier3_model.clone(),
        token_budget: session.token_budget,
        complexity: None,
    };
    if let Err(err) = tracer.record(start_event) {
        output.warn(&format!(
            "unable to write action trace — disk may be full. Session continues but trace may be incomplete. ({err})"
        ));
    }

    // Sub-phase 2.1: persist the health-check outcome (proceed paths only;
    // fatal failures exited before the session existed).
    let health_event = TraceEvent::OllamaHealthCheck {
        reachable: ollama_state.reachable,
        version: ollama_state.version.clone(),
        model_count: u32::try_from(ollama_state.models.len()).unwrap_or(u32::MAX),
        generative_model_count: u32::try_from(ollama_state.generative_models.len())
            .unwrap_or(u32::MAX),
        embedding_model_count: u32::try_from(ollama_state.embedding_models.len())
            .unwrap_or(u32::MAX),
        capability: ollama_state.capability.name().to_string(),
        failure_reason: ollama_state
            .failure_reason
            .as_ref()
            .map(|reason| reason.name().to_string()),
        check_duration_ms: ollama_state.check_duration_ms,
        selected_tier1: Some(tier_assignment.tier1_model.clone()),
        selected_tier3: Some(tier_assignment.tier3_model.clone()),
    };
    if let Err(err) = tracer.record(health_event) {
        output.warn(&format!("unable to write Ollama health-check trace: {err}"));
    }

    // Sub-phase 2.2: persist the tier assignment for the session record.
    {
        let profile = &tier_assignment.hardware_profile;
        let tier_event = TraceEvent::TierAssignment {
            tier1_model: tier_assignment.tier1_model.clone(),
            tier2_model: tier_assignment.tier2_model.clone(),
            tier3_model: tier_assignment.tier3_model.clone(),
            reasoning_model: tier_assignment.reasoning_model.clone(),
            embedding_model: tier_assignment.embedding_model.label(),
            device: profile.primary_inference_device.label().to_string(),
            device_vram_mb: profile.primary_inference_vram_mb,
            system_ram_mb: profile.system_ram_mb,
            gpu_name: profile.primary_gpu_name.clone(),
            confidence: profile.detection_confidence.label().to_string(),
            detection_method: tier_assignment.detection_method.label(),
            quality: tier_assignment.tier_quality.label().to_string(),
            usable: tier_assignment.usable,
            same_model_all_tiers: tier_assignment.same_model_all_tiers,
            warnings: tier_assignment
                .warnings
                .iter()
                .map(|warning| warning.message())
                .collect(),
            context_window_tier1: tier_assignment.context_window_tier1,
            context_window_tier3: tier_assignment.context_window_tier3,
        };
        if let Err(err) = tracer.record(tier_event) {
            output.warn(&format!("unable to write tier-assignment trace: {err}"));
        }
    }

    // Sub-phase 2.3: build the session LLMClient (synchronous construction;
    // the Phase 3 harness will drive calls through it). Token/log sinks
    // stay detached until TUI wiring lands in Phase 3, and the budget is a
    // fresh tracker with an effectively-unlimited placeholder budget
    // (task-budget configuration arrives with LBEA in Phase 8).
    let budget = Arc::new(std::sync::Mutex::new(BudgetTracker {
        task_budget: u32::MAX,
        tokens_used: 0,
        current_state: BudgetState::Nominal,
        state_history: Vec::new(),
        circuit_breaker: Default::default(),
    }));
    let llm_client = Arc::new(LLMClient::new(
        &ollama_state,
        &tier_assignment,
        &loaded.config,
        Arc::clone(&budget),
        Arc::clone(&tracer),
        TokenSinks::default(),
    ));
    log::debug!(
        "LLMClient ready: orient={} plan={} execute={}",
        llm_client.model_for(Phase::Orient, false),
        llm_client.model_for(Phase::Plan, false),
        llm_client.model_for(Phase::Execute, false)
    );

    // Sub-phase 3.3: the tool dispatcher is built below, after the
    // embedding client (real tools share its semantic searcher);
    // the PHA main loop drives turns through it.
    let tool_context = tools::ToolContext {
        session_id: session.session_id,
        project_root: session.project_root.clone(),
        tracer: Arc::clone(&tracer),
        turn: Arc::new(AtomicU32::new(1)),
    };

    // Sub-phase 2.5: structured-output readiness. The PLAN harness
    // (Phase 3) will drive call_complete_structured; here we only
    // surface the derived schema size and whether this Ollama build
    // supports schema-mode constrained decoding (≥ 0.5.0).
    log::debug!(
        "structured output ready: compressed plan schema {} bytes, schema-mode supported: {} (ollama {:?}), max {} correction attempts",
        session::structured_output::schema::compressed_schema_len(),
        session::structured_output::schema::schema_mode_supported(llm_client.version_tuple()),
        llm_client.version_tuple(),
        loaded.config.phases.plan_max_correction_attempts,
    );

    // Sub-phase 2.6: session embedding client over the knowledge-crate
    // providers. Construction/population failures degrade to
    // no-semantic-search, never abort the session. The Phase 3 harness
    // consumes the client (hybrid search + incremental updates).
    let embedding_client = match db::open(&_path) {
        Ok(snapshot_conn) => {
            // Shared per-user model cache (one download, not one
            // per project — see agent_core::config).
            let models_cache = agent_core::config::shared_model_cache_dir();
            match session::embedding::EmbeddingClient::new(
                &tier_assignment,
                &loaded.config.ollama,
                &models_cache,
                &snapshot_conn,
                Arc::clone(&tracer),
                loaded.config.knowledge.embedding_batch_size,
            ) {
                Ok(client) => {
                    let client = Arc::new(client);
                    client.spawn_population(_path.clone());
                    log::debug!(
                        "EmbeddingClient ready: model={} dims={} cache_rebuild={} coverage={:.0}% ({} embedded)",
                        client.model_name(),
                        client.dimensions(),
                        client.cache_needs_rebuild(),
                        client.coverage() * 100.0,
                        client.valid_count(),
                    );
                    Some(client)
                }
                Err(err) => {
                    log::warn!("embedding client unavailable ({err}); semantic search disabled");
                    None
                }
            }
        }
        Err(err) => {
            log::warn!("embedding client unavailable ({err}); semantic search disabled");
            None
        }
    };
    let _embedding_client = embedding_client;

    // Sub-phase 3.3: real tool services (shared project DB,
    // ReadCache, GCD layer, hybrid searcher over the embedding
    // client's semantic searcher). Any construction failure
    // degrades to the stub registry + MVP gate so the session
    // still runs; the production DdeGate shares the registry DB.
    let semantic_searcher = _embedding_client
        .as_ref()
        .map(|client| Arc::clone(client.searcher()));
    // 4.7: one pre-flight gate shared by the edit tools and the loop.
    let preflight_gate = session::pha::sim::PreflightGate::from_phases(&loaded.config.phases);
    let tool_services = (|| {
        let (registry_conn, _db_path) = db::open_project(root).ok()?;
        let conn = Arc::new(std::sync::Mutex::new(registry_conn));
        let cache = {
            let guard = conn.lock().unwrap_or_else(|p| p.into_inner());
            Arc::new(ReadCache::new(&guard, &session.session_id.to_string(), root).ok()?)
        };
        let budgets = GcdBudgets::from_config(&loaded.config.knowledge);
        let gcd = Arc::new(GcdLayer::new(
            root.to_path_buf(),
            Some(Arc::clone(&cache)),
            GcdBudgets::from_config(&loaded.config.knowledge),
        ));
        let search_service = {
            let guard = conn.lock().unwrap_or_else(|p| p.into_inner());
            knowledge::search::SearchService::open_or_create(
                &root.join(config::SEARCH_INDEX_REL_PATH),
                &guard,
            )
            .ok()
            .map(|(service, _created)| service)
        };
        let searcher = Arc::new(
            HybridSearcher::new(
                search_service,
                semantic_searcher.clone(),
                loaded.config.knowledge.rrf_k,
                loaded.config.knowledge.community_coherence_bonus,
            )
            .with_root(root.to_path_buf())
            .with_read_cache(Arc::clone(&cache))
            .with_gcd(Arc::clone(&gcd)),
        );
        let services = ToolServices {
            conn: Arc::clone(&conn),
            gcd,
            read_cache: cache,
            searcher,
            file_max_tokens: budgets.file,
            preflight_gate: Arc::clone(&preflight_gate),
        };
        Some((services, conn))
    })();
    let dispatcher = match tool_services {
        Some((services, conn)) => {
            let read_cache = Arc::clone(&services.read_cache);
            let mut dispatcher = Dispatcher::with_dde_defaults(
                real_registry(services),
                Arc::clone(&tracer),
                conn,
                loaded.config.security.ci_mode_tier2_default == "allow",
            );
            dispatcher.set_read_cache(read_cache);
            dispatcher
        }
        None => {
            log::warn!("real tool services unavailable; stub registry in use");
            Dispatcher::with_mvp_defaults(
                stub_registry(),
                Arc::clone(&tracer),
                loaded.config.security.ci_mode_tier2_default == "allow",
            )
        }
    };
    // Sub-phase 3.9: interactive runs confirm elevated tools via
    // blocking TUI popups; CI keeps the config policy.
    let dispatcher = if let Some(channels_ref) = channels.as_ref() {
        let policy: Arc<dyn session::toolcall::ConfirmationPolicy> =
            Arc::new(crate::tui::popup_policy::TuiConfirmationPolicy::new(
                Arc::clone(&tracer),
                Arc::clone(&channels_ref.control_receiver),
                crate::signals::cancel_flag(),
            ));
        dispatcher.with_confirmation_policy(policy)
    } else {
        dispatcher
    };
    log::debug!(
        "tool dispatcher ready: {} registered tools ({} orient / {} execute authorized), max {} tool rounds per turn",
        dispatcher.registry().len(),
        session::toolcall::schemas::authorized_tools(Phase::Orient).len(),
        session::toolcall::schemas::authorized_tools(Phase::Execute).len(),
        loaded.config.phases.max_tool_calls_per_turn,
    );

    // Sub-phase 3.1: run the PHA session main loop to completion.
    // (Live TUI rendering during the loop arrives in 3.9; the TUI
    // below renders the recorded session/trace as before.)
    let pha_state = Arc::new(std::sync::Mutex::new(session::pha::PhaseStateMachine::new(
        session.session_id,
        task.clone(),
        &loaded.config.phases,
        &tier_assignment,
        Arc::clone(&tracer),
    )));
    let loop_started = std::time::Instant::now();
    let loop_params = session::pha::SessionLoopParams {
        max_rounds: loaded.config.phases.max_tool_calls_per_turn,
        max_content_chars: usize::try_from(loaded.config.knowledge.tool_results_slot_tokens * 3)
            .unwrap_or(usize::MAX),
        plan_max_corrections: loaded.config.phases.plan_max_correction_attempts,
        dfpep_config: knowledge::dfpep::DFPEPConfig::from_knowledge(&loaded.config.knowledge),
        checkpoint_interval_turns: loaded.config.phases.checkpoint_interval_turns,
        budget_config: loaded.config.budget.clone(),
        sim_runner: Arc::new(session::pha::sim::SIMRunner::with_stubs(
            Arc::clone(&tracer),
            loaded.config.phases.sim_budget_ms,
            loaded.config.phases.checkpoint_interval_turns,
            session::pha::sim::pevg::PevgConfig::from_phases(&loaded.config.phases),
            session::pha::sim::TeccsConfig::from_phases(&loaded.config.phases),
            session::pha::sim::RetryPolicy::from_phases(&loaded.config.phases),
            session::pha::sim::PlanAnchorConfig::from_phases(&loaded.config.phases),
            session::pha::sim::MlldConfig::from_phases(&loaded.config.phases),
            session::pha::sim::PreflightConfig::from_phases(&loaded.config.phases),
        )),
        // 4.6: fastembed-tier sessions feed Layer-4 query
        // similarity; Ollama-kind stays lexical.
        embedding_provider: if tier_assignment.embedding_model.is_fastembed() {
            _embedding_client
                .as_ref()
                .map(|client| Arc::clone(client.provider()))
        } else {
            None
        },
        preflight_gate: Arc::clone(&preflight_gate),
        cancel: crate::signals::cancel_flag(),
    };

    // Sub-phase 3.9: interactive runs execute the loop on a worker
    // thread while the TUI renders on the main thread (the worker
    // records SessionEnded exactly once); CI runs the loop inline
    // exactly as before and records SessionEnded below.
    let mut session_end_recorded = false;
    let (loop_result, evidence, commits) = if let Some(channels) = channels {
        session_end_recorded = true;
        let worker_state = Arc::clone(&pha_state);
        let worker_budget = Arc::clone(&budget);
        let worker_llm = Arc::clone(&llm_client);
        let worker_tracer = Arc::clone(&tracer);
        let worker_root = root.to_path_buf();
        let worker_session_id = session.session_id;
        let worker_started = loop_started;
        let init_state = crate::tui::state::AppState::new(
            task.clone(),
            Some(session.session_id.to_string()),
            session.git_branch.clone(),
            crate::tui::state::TierModels {
                tier1: tier_assignment.tier1_model.clone(),
                tier2: tier_assignment.tier2_model.clone(),
                tier3: tier_assignment.tier3_model.clone(),
            },
            tier_assignment.embedding_model.label(),
            u64::from(session.token_budget),
            [
                loaded.config.phases.orient_max_turns,
                loaded.config.phases.plan_max_turns,
                loaded.config.phases.execute_max_turns,
                loaded.config.phases.verify_max_turns,
            ],
            false,
        );
        let outcome = crate::tui::run_live(init_state, channels, move || {
            let (loop_conn, _loop_path) = match db::open_project(&worker_root) {
                Ok(pair) => pair,
                Err(err) => {
                    log::warn!("live worker: could not open project DB: {err}");
                    return (session::pha::LoopResult::Failed, None, Vec::new());
                }
            };
            let result = {
                let mut guard = worker_state.lock().unwrap_or_else(|p| p.into_inner());
                let r = session::pha::run_session_blocking(
                    &mut guard,
                    &loop_conn,
                    &worker_llm,
                    &dispatcher,
                    &tool_context,
                    &worker_budget,
                    &loop_params,
                );
                record_session_ended(
                    &worker_tracer,
                    &guard,
                    &worker_budget,
                    r,
                    worker_started.elapsed().as_secs(),
                );
                r
            };
            let evidence = load_completion_evidence(&loop_conn, &worker_session_id.to_string());
            let commits = latest_commit_hashes(&loop_conn, &worker_session_id.to_string());
            (result, evidence, commits)
        })?;
        (outcome.0, outcome.1, outcome.2)
    } else {
        let (loop_conn, _loop_path) = db::open_project(root).map_err(|e| AgentError::Database {
            message: e.to_string(),
            query: None,
        })?;
        let loop_result = {
            let mut guard = pha_state.lock().unwrap_or_else(|p| p.into_inner());
            session::pha::run_session_blocking(
                &mut guard,
                &loop_conn,
                &llm_client,
                &dispatcher,
                &tool_context,
                &budget,
                &loop_params,
            )
        };
        let evidence = load_completion_evidence(&loop_conn, &session.session_id.to_string());
        let commits = latest_commit_hashes(&loop_conn, &session.session_id.to_string());
        (loop_result, evidence, commits)
    };
    let loop_wall_secs = loop_started.elapsed().as_secs();
    let pha_guard = pha_state.lock().unwrap_or_else(|p| p.into_inner());
    let loop_total_turns = pha_guard.turn_counters.total();
    let loop_total_tokens = match budget.lock() {
        Ok(tracker) => tracker.tokens_used,
        Err(poisoned) => poisoned.into_inner().tokens_used,
    };
    let loop_task_budget = match budget.lock() {
        Ok(tracker) => tracker.task_budget,
        Err(poisoned) => poisoned.into_inner().task_budget,
    };

    match loop_result {
        session::pha::LoopResult::TaskComplete | session::pha::LoopResult::PartialComplete => {
            let partial = matches!(loop_result, session::pha::LoopResult::PartialComplete);
            if partial {
                output.line("Task Partially Complete (forced completion at VERIFY turn limit)");
            } else {
                output.line("Task Complete (Phase 3 MVP)");
            }
            match &evidence {
                Some(ev) => {
                    output.line(&format!("Summary: {}", ev.summary));
                    if !ev.files_modified.is_empty() {
                        output.line(&format!(
                            "Files modified: {}",
                            ev.files_modified
                                .iter()
                                .map(|p| p.display().to_string())
                                .collect::<Vec<_>>()
                                .join(", ")
                        ));
                    }
                    output.line(&format!(
                        "Tests: {}",
                        criteria_label(&ev.dde_criteria.tests_pass)
                    ));
                    output.line(&format!(
                        "Lint: {}",
                        criteria_label(&ev.dde_criteria.lint_pass)
                    ));
                    if !commits.is_empty() {
                        output.line(&format!("Commits: {}", commits.join(", ")));
                    }
                }
                None => {
                    if let Some(summary) = &pha_guard.verify_state.completion_summary {
                        output.line(&format!("Summary: {summary}"));
                    }
                    if !pha_guard.verify_state.edited_files.is_empty() {
                        output.line(&format!(
                            "Files edited: {}",
                            pha_guard.verify_state.edited_files.join(", ")
                        ));
                    }
                    output.line(&format!(
                        "Tests: {}",
                        if pha_guard.verify_state.tests_passed {
                            "passing (run_tests observed)"
                        } else {
                            "no passing run_tests observed"
                        }
                    ));
                }
            }
            output.line(&format!(
                "Session: {loop_total_turns} turns, {loop_total_tokens} tokens, {loop_wall_secs}s"
            ));
        }
        session::pha::LoopResult::Interrupted => {
            let (done_names, remaining_names) = node_progress_names(&pha_guard);
            output.line("Session interrupted. Progress saved.");
            output.line(&format!(
                "Completed: {}/{total} nodes ({done})",
                done_names.len(),
                done = done_names.join(", "),
                total = done_names.len() + remaining_names.len()
            ));
            output.line(&format!("Remaining: {}", remaining_names.join(", ")));
            output.line(&format!(
                "Resume with: agent session resume {}",
                session.session_id
            ));
            output.line("Or:          agent session resume last");
        }
        session::pha::LoopResult::BudgetExhausted => {
            let (done_names, remaining_names) = node_progress_names(&pha_guard);
            output.line(&format!(
                "Session halted: token budget exhausted ({loop_total_tokens}/{loop_task_budget} tokens)."
            ));
            output.line("Progress saved:");
            output.line(&format!(
                "  Completed: {}/{} nodes",
                done_names.len(),
                done_names.len() + remaining_names.len()
            ));
            if !pha_guard.execute_state.session_edited_files.is_empty() {
                output.line(&format!(
                    "  Edited: {}",
                    pha_guard.execute_state.session_edited_files.join(", ")
                ));
            }
            output.line("The session can be resumed with an extended budget:");
            output.line("  config: budget.complex_task_tokens (raise, then resume)");
            output.line(&format!(
                "  then: agent session resume {}",
                session.session_id
            ));
        }
        other => {
            output.warn(&format!(
                "Session ended without completion ({other:?}) after {loop_total_turns} turns, {loop_total_tokens} tokens."
            ));
        }
    }
    let exit_result: Result<(), AgentError> = match loop_result {
        session::pha::LoopResult::TaskComplete | session::pha::LoopResult::PartialComplete => {
            Ok(())
        }
        session::pha::LoopResult::Halted | session::pha::LoopResult::BudgetExhausted => {
            Err(AgentError::Halted {
                message: format!(
                    "session halted after {loop_total_turns} turns ({loop_total_tokens} tokens)"
                ),
            })
        }
        session::pha::LoopResult::Failed => Err(AgentError::SessionFailed {
            message: "session loop failed".to_string(),
        }),
        session::pha::LoopResult::Interrupted => Err(AgentError::Interrupted {
            checkpoint_exists: true,
        }),
    };

    if !session_end_recorded {
        record_session_ended(&tracer, &pha_guard, &budget, loop_result, loop_wall_secs);
        let llm_metrics = llm_client.metrics();
        log::debug!(
            "LLMClient metrics at session end: {} calls, {} retries",
            llm_metrics.total_calls,
            llm_metrics.total_retries
        );
    }
    exit_result
}

/// Display label for one DDE criterion in completion reports.
pub(super) fn criteria_label(result: &CriteriaResult) -> String {
    match result {
        CriteriaResult::Pass => "PASS".to_string(),
        CriteriaResult::NotRequired { .. } => "NOT_REQUIRED".to_string(),
        CriteriaResult::Partial { .. } => "PARTIAL".to_string(),
        CriteriaResult::Fail { reason } => format!("FAIL ({reason})"),
    }
}

/// Latest completion evidence recorded for a session, if any.
pub(super) fn load_completion_evidence(
    conn: &Connection,
    session_id: &str,
) -> Option<agent_core::types::CompletionEvidence> {
    let mut stmt = conn
        .prepare(
            "SELECT completion_evidence FROM task_plans \
             WHERE session_id = ?1 AND completion_evidence IS NOT NULL \
             ORDER BY rowid DESC LIMIT 1",
        )
        .ok()?;
    let json: Option<String> = stmt
        .query_row(rusqlite::params![session_id], |row| row.get(0))
        .ok()?;
    serde_json::from_str(json?.as_str()).ok()
}

/// Commit hashes from the latest EXECUTE_COMPLETE trace payload.
pub(super) fn latest_commit_hashes(conn: &Connection, session_id: &str) -> Vec<String> {
    let payload: Option<String> = conn
        .query_row(
            "SELECT payload FROM action_trace \
             WHERE session_id = ?1 AND action_type = 'EXECUTE_COMPLETE' \
             ORDER BY rowid DESC LIMIT 1",
            rusqlite::params![session_id],
            |row| row.get(0),
        )
        .ok()
        .flatten();
    let Some(payload) = payload else {
        return Vec::new();
    };
    let Ok(value) = serde_json::from_str::<serde_json::Value>(&payload) else {
        return Vec::new();
    };
    value
        .get("commits")
        .and_then(serde_json::Value::as_array)
        .map_or_else(Vec::new, |items| {
            items
                .iter()
                .filter_map(|item| {
                    item.as_str().map_or_else(
                        || {
                            item.get("hash")
                                .or_else(|| item.get("commit"))
                                .and_then(serde_json::Value::as_str)
                                .map(str::to_string)
                        },
                        |s| Some(s.to_string()),
                    )
                })
                .collect()
        })
}

/// (completed, remaining) TDG node qualified names for the
/// interruption report (sub-phase 3.8).
pub(super) fn node_progress_names(
    state: &session::pha::PhaseStateMachine,
) -> (Vec<String>, Vec<String>) {
    let Some(plan) = &state.plan_state.task_plan_full else {
        return (Vec::new(), Vec::new());
    };
    let mut done = Vec::new();
    let mut remaining = Vec::new();
    for node in &plan.nodes {
        if state
            .execute_state
            .completed_node_ids
            .contains(&node.node_id)
        {
            done.push(node.qualified_name.clone());
        } else {
            remaining.push(node.qualified_name.clone());
        }
    }
    (done, remaining)
}

/// Sub-phase 3.9: record `SessionEnded` exactly once — from the
/// worker thread in live mode, from the main thread in CI mode.
/// Recording emits `StateUpdate::SessionComplete` via the tracer
/// so the final TUI frame shows the completion block.
pub(super) fn record_session_ended(
    tracer: &Tracer,
    state: &session::pha::PhaseStateMachine,
    budget: &Arc<std::sync::Mutex<BudgetTracker>>,
    result: session::pha::LoopResult,
    wall_secs: u64,
) {
    let (final_status, verdict) = match result {
        session::pha::LoopResult::TaskComplete => {
            (SessionStatus::Completed, CompletionVerdict::Complete)
        }
        session::pha::LoopResult::PartialComplete => {
            (SessionStatus::Completed, CompletionVerdict::PartialComplete)
        }
        session::pha::LoopResult::Failed => (SessionStatus::Failed, CompletionVerdict::Blocked),
        session::pha::LoopResult::Halted | session::pha::LoopResult::BudgetExhausted => {
            (SessionStatus::Halted, CompletionVerdict::PartialComplete)
        }
        session::pha::LoopResult::Interrupted => {
            (SessionStatus::Halted, CompletionVerdict::Blocked)
        }
    };
    let nodes_total = state
        .plan_state
        .validated_edit_plan
        .as_ref()
        .map_or(0, |plan| plan.topological_order.len())
        .max(
            state
                .plan_state
                .task_plan_full
                .as_ref()
                .map_or(0, |plan| plan.topological_order.len()),
        );
    let total_tokens = match budget.lock() {
        Ok(tracker) => tracker.tokens_used,
        Err(poisoned) => poisoned.into_inner().tokens_used,
    };
    let end_event = TraceEvent::SessionEnded {
        final_status,
        verdict,
        total_tokens,
        total_turns: state.turn_counters.total(),
        wall_time_seconds: wall_secs,
        nodes_completed: u32::try_from(state.execute_state.completed_count()).unwrap_or(u32::MAX),
        nodes_total: u32::try_from(nodes_total).unwrap_or(u32::MAX),
    };
    if let Err(err) = tracer.record(end_event) {
        log::warn!("unable to write session-end trace: {err}");
    }
    if let Err(err) = tracer.flush() {
        log::warn!("unable to flush action trace: {err}");
    }
}
