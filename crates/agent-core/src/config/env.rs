use super::env_macros::{set_env, set_env_opt_string};
use super::{Config, ConfigError, McpTransport};

/// Apply `AGENT_<SECTION>_<FIELD>` overrides using `lookup(section, key)`.
pub fn apply_env(
    cfg: &mut Config,
    lookup: &dyn Fn(&str, &str) -> Option<String>,
) -> Result<(), ConfigError> {
    apply_ollama(cfg, lookup)?;
    apply_budget(cfg, lookup)?;
    apply_phases(cfg, lookup)?;
    super::env_more::apply_knowledge(cfg, lookup)?;
    super::env_more::apply_git(cfg, lookup)?;
    super::env_more::apply_verification(cfg, lookup)?;
    super::env_more::apply_tools(cfg, lookup)?;
    super::env_more::apply_security(cfg, lookup)?;
    apply_mcp(cfg, lookup)?;
    Ok(())
}

fn apply_ollama(
    cfg: &mut Config,
    lookup: &dyn Fn(&str, &str) -> Option<String>,
) -> Result<(), ConfigError> {
    set_env!(lookup, "OLLAMA", "HOST", cfg.ollama.host);
    set_env!(
        lookup,
        "OLLAMA",
        "TIMEOUT_SECONDS",
        cfg.ollama.timeout_seconds
    );
    set_env_opt_string!(lookup, "OLLAMA", "TIER1_MODEL", cfg.ollama.tier1_model);
    set_env_opt_string!(lookup, "OLLAMA", "TIER2_MODEL", cfg.ollama.tier2_model);
    set_env_opt_string!(lookup, "OLLAMA", "TIER3_MODEL", cfg.ollama.tier3_model);
    set_env_opt_string!(
        lookup,
        "OLLAMA",
        "REASONING_MODEL",
        cfg.ollama.reasoning_model
    );
    set_env!(
        lookup,
        "OLLAMA",
        "EMBEDDING_MODEL",
        cfg.ollama.embedding_model
    );
    set_env!(lookup, "OLLAMA", "PULL_ON_START", cfg.ollama.pull_on_start);
    set_env!(lookup, "OLLAMA", "MAX_RETRIES", cfg.ollama.max_retries);
    set_env!(
        lookup,
        "OLLAMA",
        "RETRY_BASE_DELAY_MS",
        cfg.ollama.retry_base_delay_ms
    );
    set_env!(
        lookup,
        "OLLAMA",
        "TEMPERATURE_ORIENT",
        cfg.ollama.temperature_orient
    );
    set_env!(
        lookup,
        "OLLAMA",
        "TEMPERATURE_PLAN",
        cfg.ollama.temperature_plan
    );
    set_env!(
        lookup,
        "OLLAMA",
        "TEMPERATURE_EXECUTE",
        cfg.ollama.temperature_execute
    );
    Ok(())
}

fn apply_budget(
    cfg: &mut Config,
    lookup: &dyn Fn(&str, &str) -> Option<String>,
) -> Result<(), ConfigError> {
    set_env!(
        lookup,
        "BUDGET",
        "SIMPLE_TASK_TOKENS",
        cfg.budget.simple_task_tokens
    );
    set_env!(
        lookup,
        "BUDGET",
        "MODERATE_TASK_TOKENS",
        cfg.budget.moderate_task_tokens
    );
    set_env!(
        lookup,
        "BUDGET",
        "COMPLEX_TASK_TOKENS",
        cfg.budget.complex_task_tokens
    );
    set_env!(
        lookup,
        "BUDGET",
        "MAX_TASK_TOKENS",
        cfg.budget.max_task_tokens
    );
    set_env!(
        lookup,
        "BUDGET",
        "WARN_THRESHOLD",
        cfg.budget.warn_threshold
    );
    set_env!(
        lookup,
        "BUDGET",
        "CRITICAL_THRESHOLD",
        cfg.budget.critical_threshold
    );
    set_env!(
        lookup,
        "BUDGET",
        "EXHAUSTED_THRESHOLD",
        cfg.budget.exhausted_threshold
    );
    set_env!(
        lookup,
        "BUDGET",
        "CIRCUIT_BREAKER_SOFT",
        cfg.budget.circuit_breaker_soft
    );
    set_env!(
        lookup,
        "BUDGET",
        "CIRCUIT_BREAKER_MEDIUM",
        cfg.budget.circuit_breaker_medium
    );
    set_env!(
        lookup,
        "BUDGET",
        "CIRCUIT_BREAKER_HARD",
        cfg.budget.circuit_breaker_hard
    );
    Ok(())
}

fn apply_phases(
    cfg: &mut Config,
    lookup: &dyn Fn(&str, &str) -> Option<String>,
) -> Result<(), ConfigError> {
    set_env!(
        lookup,
        "PHASES",
        "ORIENT_MAX_TURNS",
        cfg.phases.orient_max_turns
    );
    set_env!(
        lookup,
        "PHASES",
        "MAX_TOOL_CALLS_PER_TURN",
        cfg.phases.max_tool_calls_per_turn
    );
    set_env!(
        lookup,
        "PHASES",
        "PLAN_MAX_CORRECTION_ATTEMPTS",
        cfg.phases.plan_max_correction_attempts
    );
    set_env!(
        lookup,
        "PHASES",
        "PLAN_MAX_TURNS",
        cfg.phases.plan_max_turns
    );
    set_env!(
        lookup,
        "PHASES",
        "EXECUTE_MAX_TURNS",
        cfg.phases.execute_max_turns
    );
    set_env!(
        lookup,
        "PHASES",
        "VERIFY_MAX_TURNS",
        cfg.phases.verify_max_turns
    );
    set_env!(
        lookup,
        "PHASES",
        "ORIENT_CONTEXT_TOKENS",
        cfg.phases.orient_context_tokens
    );
    set_env!(
        lookup,
        "PHASES",
        "PLAN_CONTEXT_TOKENS",
        cfg.phases.plan_context_tokens
    );
    set_env!(
        lookup,
        "PHASES",
        "EXECUTE_CONTEXT_TOKENS",
        cfg.phases.execute_context_tokens
    );
    set_env!(
        lookup,
        "PHASES",
        "VERIFY_CONTEXT_TOKENS",
        cfg.phases.verify_context_tokens
    );
    set_env!(
        lookup,
        "PHASES",
        "CHECKPOINT_INTERVAL_TURNS",
        cfg.phases.checkpoint_interval_turns
    );
    set_env!(
        lookup,
        "PHASES",
        "CHECKPOINT_HIGH_PEVG_THRESHOLD",
        cfg.phases.checkpoint_high_pevg_threshold
    );
    set_env!(
        lookup,
        "PHASES",
        "CHECKPOINT_MIN_INTERVAL_TURNS",
        cfg.phases.checkpoint_min_interval_turns
    );
    set_env!(
        lookup,
        "PHASES",
        "FLAE_MAX_RETRIES_PER_NODE",
        cfg.phases.flae_max_retries_per_node
    );
    set_env!(
        lookup,
        "PHASES",
        "FLAE_MAX_RETRIES_PER_SESSION",
        cfg.phases.flae_max_retries_per_session
    );
    set_env!(
        lookup,
        "PHASES",
        "FLAE_ESCALATION_COOLDOWN_TURNS",
        cfg.phases.flae_escalation_cooldown_turns
    );
    set_env!(
        lookup,
        "PHASES",
        "ANCHOR_TRIM_AFTER_TURNS",
        cfg.phases.anchor_trim_after_turns
    );
    set_env!(
        lookup,
        "PHASES",
        "ANCHOR_BLOCK_AFTER_TURNS",
        cfg.phases.anchor_block_after_turns
    );
    set_env!(
        lookup,
        "PHASES",
        "ANCHOR_TRIM_MESSAGES",
        cfg.phases.anchor_trim_messages
    );
    set_env!(
        lookup,
        "PHASES",
        "LOOP_DETECTION_WINDOW_TURNS",
        cfg.phases.loop_detection_window_turns
    );
    set_env!(
        lookup,
        "PHASES",
        "PREFLIGHT_ENABLED",
        cfg.phases.preflight_enabled
    );
    set_env!(
        lookup,
        "PHASES",
        "PREFLIGHT_LINT_TIMEOUT_MS",
        cfg.phases.preflight_lint_timeout_ms
    );
    set_env!(lookup, "PHASES", "SIM_BUDGET_MS", cfg.phases.sim_budget_ms);
    set_env!(
        lookup,
        "PHASES",
        "PEVG_WINDOW_TURNS",
        cfg.phases.pevg_window_turns
    );
    set_env!(
        lookup,
        "PHASES",
        "PEVG_HEALTHY_THRESHOLD",
        cfg.phases.pevg_healthy_threshold
    );
    set_env!(
        lookup,
        "PHASES",
        "PEVG_NOMINAL_THRESHOLD",
        cfg.phases.pevg_nominal_threshold
    );
    set_env!(
        lookup,
        "PHASES",
        "PEVG_DEGRADED_THRESHOLD",
        cfg.phases.pevg_degraded_threshold
    );
    Ok(())
}

fn apply_mcp(
    cfg: &mut Config,
    lookup: &dyn Fn(&str, &str) -> Option<String>,
) -> Result<(), ConfigError> {
    set_env!(lookup, "MCP", "ENABLED", cfg.mcp.enabled);
    if let Some(raw) = lookup("MCP", "TRANSPORT") {
        cfg.mcp.transport = match raw.to_lowercase().as_str() {
            "stdio" => McpTransport::Stdio,
            "http" => McpTransport::Http,
            _ => {
                return Err(ConfigError::Env(format!(
                    "[mcp.transport] must be 'stdio' or 'http' (got '{raw}')"
                )))
            }
        };
    }
    set_env!(lookup, "MCP", "PORT", cfg.mcp.port);
    set_env!(lookup, "MCP", "BIND_ADDRESS", cfg.mcp.bind_address);
    Ok(())
}
