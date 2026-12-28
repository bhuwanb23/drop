//! `agent config check-ollama` (sub-phases 2.1/2.2): runs the session
//! health check, probes hardware, assigns model tiers, and prints a human
//! report — Connection / Available Models / Tier Assignment / Hardware
//! Assessment / Capability Assessment — or, with `--json`, the serialized
//! `OllamaState` on stdout (2.1 shape unchanged). Exit 0 only when Ollama
//! is reachable, the tier assignment is usable, and no explicit override
//! is invalid.

use agent_core::config;
use agent_core::types::AgentError;
use session::ollama::check::{TAGS_TIMEOUT, VERSION_TIMEOUT};
use session::ollama::hardware::{detect_hardware, HardwareProfile};
use session::ollama::tiers::{
    assign_tiers, table::estimated_vram_mb, TierAssignment, TierAssignmentError,
};
use session::ollama::{OllamaCapability, OllamaModel, OllamaState, REQUIRED_VERSION};

use crate::cli::GlobalArgs;
use crate::output::Output;

pub fn execute(global: &GlobalArgs, output: &Output, json: bool) -> Result<(), AgentError> {
    let root = &global.resolved_project_root;
    let loaded = config::load_project(root, cfg!(feature = "browser"), config::axe_in_path())
        .map_err(|e| AgentError::Config {
            message: e.to_string(),
            field: None,
        })?;
    for warning in &loaded.warnings {
        output.warn(warning);
    }

    let ollama_config = &loaded.config.ollama;
    let state = session::run_health_check(
        &ollama_config.host,
        VERSION_TIMEOUT,
        TAGS_TIMEOUT,
        ollama_config,
    );
    let profile = detect_hardware();
    let assignment = if state.reachable {
        Some(assign_tiers(&state, ollama_config, &profile))
    } else {
        None
    };

    if json {
        let text = serde_json::to_string_pretty(&state).map_err(|e| AgentError::Ollama {
            message: format!("could not serialize health-check state: {e}"),
            model: None,
            status_code: None,
        })?;
        println!("{text}");
        return exit_status(&state, &assignment);
    }

    print_human(output, &state, &profile, &assignment);
    exit_status(&state, &assignment)
}

fn exit_status(
    state: &OllamaState,
    assignment: &Option<Result<TierAssignment, TierAssignmentError>>,
) -> Result<(), AgentError> {
    match assignment {
        Some(Err(_)) => Err(AgentError::Ollama {
            message: "invalid tier configuration; see output above".to_string(),
            model: None,
            status_code: None,
        }),
        Some(Ok(assignment)) if !assignment.usable => Err(AgentError::Ollama {
            message: "no viable model configuration for this hardware; see output above"
                .to_string(),
            model: None,
            status_code: None,
        }),
        _ if state.reachable => Ok(()),
        _ => Err(AgentError::Ollama {
            message: "Ollama is not reachable; see output above".to_string(),
            model: None,
            status_code: None,
        }),
    }
}

fn format_size(bytes: u64) -> String {
    const MIB: f64 = 1024.0 * 1024.0;
    let value = bytes as f64;
    if value >= MIB * 1024.0 {
        format!("{:.1} GB", value / (MIB * 1024.0))
    } else {
        format!("{:.0} MB", value / MIB)
    }
}

fn format_mb(mb: u64) -> String {
    format_size(mb * 1024 * 1024)
}

fn model_line(model: &OllamaModel) -> String {
    let mut line = format!(
        "    {} — {:.1}B, {}, {}",
        model.name,
        model.parameter_count_billions,
        format_size(model.size_bytes),
        if model.quantization.is_empty() {
            "unknown quantization"
        } else {
            &model.quantization
        }
    );
    if model.is_reasoning_model {
        line.push_str(" [reasoning]");
    }
    line
}

fn tier_line(state: &OllamaState, label: &str, name: &str) -> String {
    match state.models.iter().find(|m| m.name == name) {
        Some(model) => format!(
            "  {label}: {name} ← {} (~{} VRAM)",
            format_size(model.size_bytes),
            format_mb(estimated_vram_mb(model))
        ),
        None => format!("  {label}: {name}"),
    }
}

fn print_human(
    output: &Output,
    state: &OllamaState,
    profile: &HardwareProfile,
    assignment: &Option<Result<TierAssignment, TierAssignmentError>>,
) {
    output.line("Ollama Health Check");
    output.line("===================");
    output.line("");
    output.line("Connection");
    output.line(&format!("  Host: {}", state.host));
    if state.reachable {
        output.line(&format!(
            "  Status: ✓ reachable (checked in {} ms)",
            state.check_duration_ms
        ));
    } else {
        output.line("  Status: ✗ unreachable");
    }
    match &state.version {
        Some(version) if state.version_adequate => {
            output.line(&format!(
                "  Version: {version} ✓ adequate (≥ {REQUIRED_VERSION})"
            ));
        }
        Some(version) => {
            output.line(&format!(
                "  Version: {version} ⚠ too old (minimum {REQUIRED_VERSION})"
            ));
        }
        None => output.line("  Version: unknown"),
    }
    if let Some(reason) = &state.failure_reason {
        output.line(&format!("  Failure: {}", reason.name()));
    }
    output.line("");
    output.line("Available Models");
    let generative: Vec<&OllamaModel> = state
        .models
        .iter()
        .filter(|m| !m.is_embedding_model)
        .collect();
    let embedding: Vec<&OllamaModel> = state
        .models
        .iter()
        .filter(|m| m.is_embedding_model)
        .collect();
    output.line(&format!("  Generative ({}):", generative.len()));
    for model in &generative {
        output.line(&model_line(model));
    }
    output.line(&format!("  Embedding ({}):", embedding.len()));
    for model in &embedding {
        output.line(&model_line(model));
    }
    if state.models.is_empty() {
        output.line("  (no models reported)");
    }
    output.line("");
    output.line("Tier Assignment");
    match assignment {
        None => output.line("  (unavailable — Ollama unreachable)"),
        Some(Err(err)) => {
            output.line(&session::ollama::messages::assignment_error(err));
        }
        Some(Ok(assignment)) => {
            output.line(&tier_line(
                state,
                "Tier 1 (ORIENT/VERIFY)",
                &assignment.tier1_model,
            ));
            output.line(&tier_line(state, "Tier 2 (PLAN)", &assignment.tier2_model));
            output.line(&tier_line(
                state,
                "Tier 3 (EXECUTE)",
                &assignment.tier3_model,
            ));
            match &assignment.reasoning_model {
                Some(name) => output.line(&tier_line(state, "Reasoning (complex)", name)),
                None => output.line("  Reasoning (complex): —"),
            }
            output.line(&format!(
                "  Embedding: {}",
                assignment.embedding_model.label()
            ));
            output.line(&format!("  Quality: {}", assignment.tier_quality.label()));
            output.line(&format!(
                "  Detection: {}",
                assignment.detection_method.label()
            ));
            for warning in &assignment.warnings {
                output.line(&format!("  ⚠ {}", warning.message()));
            }
            if !assignment.usable {
                output.line("");
                output.line(&session::ollama::messages::unusable_assignment(assignment));
            }
        }
    }
    output.line("");
    output.line("Hardware Assessment");
    let device_name = profile
        .primary_gpu_name
        .as_ref()
        .map(|name| format!(" ({name})"))
        .unwrap_or_default();
    output.line(&format!(
        "  Primary device: {}{device_name} — {} effective",
        profile.primary_inference_device.label(),
        format_mb(profile.primary_inference_vram_mb)
    ));
    if let Some(nvidia) = profile.nvidia_vram_mb {
        output.line(&format!("  NVIDIA VRAM total: {}", format_mb(nvidia)));
    }
    if let Some(apple) = profile.apple_silicon_memory_mb {
        output.line(&format!(
            "  Apple Silicon unified memory: {} effective",
            format_mb(apple)
        ));
    }
    if let Some(amd) = profile.amd_vram_mb {
        output.line(&format!(
            "  AMD VRAM (after ROCm discount): {}",
            format_mb(amd)
        ));
    }
    output.line(&format!(
        "  System RAM: {} (CPU inference budget {})",
        format_mb(profile.system_ram_mb),
        format_mb(profile.cpu_inference_budget_mb)
    ));
    if profile.gpu_count > 0 {
        output.line(&format!("  GPUs detected: {}", profile.gpu_count));
    }
    output.line(&format!(
        "  Detection confidence: {}",
        profile.detection_confidence.label()
    ));
    for warning in &profile.detection_warnings {
        output.line(&format!("  ⚠ {warning}"));
    }
    output.line("");
    output.line("Capability Assessment");
    match &state.capability {
        OllamaCapability::FullCapability => {
            output.line("  ✓ FullCapability — generative and embedding models available");
        }
        OllamaCapability::NoEmbedding => {
            output.line("  ⚠ NoEmbedding — semantic search falls back to built-in fastembed");
        }
        OllamaCapability::NoGenerative => {
            output.line("  ✗ NoGenerative — no model can generate responses");
        }
        OllamaCapability::Unavailable => {
            output.line("  ✗ Unavailable — Ollama unreachable or no models installed");
        }
        OllamaCapability::CapabilityDegraded { reason } => {
            output.line(&format!("  ⚠ CapabilityDegraded — {reason}"));
        }
    }
    for warning in &state.warnings {
        output.line(&format!("  ⚠ {warning}"));
    }
    if !state.reachable {
        output.line("");
        output.line(&session::ollama::messages::fatal_message(state));
    }
}
