use url::Url;

use super::{Config, McpTransport, ValidationReport};

const SUPPORTED_LANGUAGES: &[&str] = &[
    "rust",
    "python",
    "typescript",
    "javascript",
    "go",
    "java",
    "c",
    "cpp",
    "ruby",
    "toml",
    "json",
    "yaml",
    "sql",
];

const STANDARD_EMBEDDING_DIMS: &[u32] = &[384, 512, 768, 1024, 1536, 3072];

const SUPPORTED_ECOSYSTEMS: &[&str] = &["cargo", "pip", "npm", "yarn", "pnpm", "gem", "go"];

/// Check pure config rules: ranges, ordering, URL shape. No filesystem or PATH.
pub fn validate(config: &Config) -> ValidationReport {
    validate_with_env(config, true, true)
}

/// Full validation, including environment checks for browser and axe.
pub fn validate_with_env(
    config: &Config,
    browser_compiled: bool,
    axe_available: bool,
) -> ValidationReport {
    let mut r = ValidationReport::default();
    check_ollama(config, &mut r);
    check_budget_and_phases(config, &mut r);
    check_knowledge_and_git(config, &mut r);
    check_verification(config, &mut r);
    check_tools_security_mcp(config, browser_compiled, axe_available, &mut r);
    r
}

fn check_ollama(config: &Config, r: &mut ValidationReport) {
    let o = &config.ollama;
    match Url::parse(&o.host) {
        Ok(u) if u.scheme() == "http" || u.scheme() == "https" => {}
        _ => r.errors.push(format!(
            "[ollama.host] must be a valid HTTP URL (got '{}'). Example: http://localhost:11434",
            o.host
        )),
    }
    if !(10..=600).contains(&o.timeout_seconds) {
        r.errors.push(format!(
            "[ollama.timeout_seconds] must be between 10 and 600 (got {})",
            o.timeout_seconds
        ));
    }
    if !(0..=10).contains(&o.max_retries) {
        r.errors.push(format!(
            "[ollama.max_retries] must be between 0 and 10 (got {})",
            o.max_retries
        ));
    }
    if !(100..=30000).contains(&o.retry_base_delay_ms) {
        r.errors.push(format!(
            "[ollama.retry_base_delay_ms] must be between 100 and 30000 (got {})",
            o.retry_base_delay_ms
        ));
    }
    for (name, val) in [
        ("temperature_orient", o.temperature_orient),
        ("temperature_plan", o.temperature_plan),
        ("temperature_execute", o.temperature_execute),
    ] {
        if !(0.0..=2.0).contains(&val) {
            r.errors.push(format!(
                "[ollama.{name}] must be between 0.0 and 2.0 (got {val})"
            ));
        }
    }
    for (name, val) in [
        ("tier1_model", &o.tier1_model),
        ("tier2_model", &o.tier2_model),
        ("tier3_model", &o.tier3_model),
        ("reasoning_model", &o.reasoning_model),
    ] {
        if val.as_ref().is_some_and(|v| v.trim().is_empty()) {
            r.errors
                .push(format!("[ollama.{name}] must not be empty when set"));
        }
    }
    if o.embedding_model.trim().is_empty() {
        r.errors
            .push("[ollama.embedding_model] must not be empty".into());
    }
}

fn check_budget_and_phases(config: &Config, r: &mut ValidationReport) {
    let b = &config.budget;
    if !(5000..=50000).contains(&b.simple_task_tokens) {
        r.errors
            .push("[budget.simple_task_tokens] must be between 5000 and 50000".into());
    }
    if !(10000..=100000).contains(&b.moderate_task_tokens)
        || b.moderate_task_tokens <= b.simple_task_tokens
    {
        r.errors.push("[budget.moderate_task_tokens] must be greater than simple_task_tokens and between 10000 and 100000".into());
    }
    if !(30000..=200000).contains(&b.complex_task_tokens)
        || b.complex_task_tokens <= b.moderate_task_tokens
    {
        r.errors.push("[budget.complex_task_tokens] must be greater than moderate_task_tokens and between 30000 and 200000".into());
    }
    if !(50000..=500000).contains(&b.max_task_tokens) || b.max_task_tokens < b.complex_task_tokens {
        r.errors.push(
            "[budget.max_task_tokens] must be >= complex_task_tokens and between 50000 and 500000"
                .into(),
        );
    }
    if !(b.warn_threshold > 0.0 && b.warn_threshold < b.critical_threshold) {
        r.errors.push(
            "[budget.warn_threshold] must be between 0.0 and 1.0, and less than critical_threshold"
                .into(),
        );
    }
    if !(b.critical_threshold > b.warn_threshold && b.critical_threshold < b.exhausted_threshold) {
        r.errors
            .push("[budget.critical_threshold] must be between warn_threshold and 1.0".into());
    }
    if !(b.exhausted_threshold > b.critical_threshold && b.exhausted_threshold < 1.0) {
        r.errors
            .push("[budget.exhausted_threshold] must be between critical_threshold and 1.0".into());
    }
    if !(1..=20).contains(&b.circuit_breaker_soft) {
        r.errors
            .push("[budget.circuit_breaker_soft] must be between 1 and 20".into());
    }
    if !(2..=50).contains(&b.circuit_breaker_medium)
        || b.circuit_breaker_medium <= b.circuit_breaker_soft
    {
        r.errors.push(
            "[budget.circuit_breaker_medium] must be > circuit_breaker_soft and between 2 and 50"
                .into(),
        );
    }
    if !(3..=100).contains(&b.circuit_breaker_hard)
        || b.circuit_breaker_hard <= b.circuit_breaker_medium
    {
        r.errors.push(
            "[budget.circuit_breaker_hard] must be > circuit_breaker_medium and between 3 and 100"
                .into(),
        );
    }

    let p = &config.phases;
    if !(2..=15).contains(&p.orient_max_turns) {
        r.errors
            .push("[phases.orient_max_turns] must be between 2 and 15".into());
    }
    if !(1..=10).contains(&p.plan_max_turns) {
        r.errors
            .push("[phases.plan_max_turns] must be between 1 and 10".into());
    }
    if !(5..=50).contains(&p.execute_max_turns) {
        r.errors
            .push("[phases.execute_max_turns] must be between 5 and 50".into());
    }
    if !(1..=5).contains(&p.verify_max_turns) {
        r.errors
            .push("[phases.verify_max_turns] must be between 1 and 5".into());
    }
    if !(1..=50).contains(&p.max_tool_calls_per_turn) {
        r.errors
            .push("[phases.max_tool_calls_per_turn] must be between 1 and 50".into());
    }
    if !(0..=10).contains(&p.plan_max_correction_attempts) {
        r.errors
            .push("[phases.plan_max_correction_attempts] must be between 0 and 10".into());
    }
    if !(2000..=32000).contains(&p.orient_context_tokens) {
        r.errors
            .push("[phases.orient_context_tokens] must be between 2000 and 32000".into());
    }
    if !(4000..=32000).contains(&p.plan_context_tokens) {
        r.errors
            .push("[phases.plan_context_tokens] must be between 4000 and 32000".into());
    }
    if !(8000..=64000).contains(&p.execute_context_tokens) {
        r.errors
            .push("[phases.execute_context_tokens] must be between 8000 and 64000".into());
    }
    if p.execute_context_tokens <= p.orient_context_tokens
        || p.execute_context_tokens <= p.plan_context_tokens
    {
        r.errors.push("[phases.execute_context_tokens] must be greater than orient_context_tokens and plan_context_tokens".into());
    }
    if !(1000..=16000).contains(&p.verify_context_tokens) {
        r.errors
            .push("[phases.verify_context_tokens] must be between 1000 and 16000".into());
    }
    if !(1..=10).contains(&p.checkpoint_interval_turns) {
        r.errors
            .push("[phases.checkpoint_interval_turns] must be between 1 and 10".into());
    }
    if !(1..=10).contains(&p.checkpoint_min_interval_turns) {
        r.errors
            .push("[phases.checkpoint_min_interval_turns] must be between 1 and 10".into());
    }
    if p.flae_max_retries_per_node > 5 {
        r.errors
            .push("[phases.flae_max_retries_per_node] must be between 0 and 5".into());
    }
    if p.flae_max_retries_per_session > 20 {
        r.errors
            .push("[phases.flae_max_retries_per_session] must be between 0 and 20".into());
    }
    if p.flae_escalation_cooldown_turns > 5 {
        r.errors
            .push("[phases.flae_escalation_cooldown_turns] must be between 0 and 5".into());
    }
    if p.anchor_trim_after_turns > 10 {
        r.errors
            .push("[phases.anchor_trim_after_turns] must be between 0 and 10".into());
    }
    if p.anchor_block_after_turns > 20 {
        r.errors
            .push("[phases.anchor_block_after_turns] must be between 0 and 20".into());
    }
    if p.anchor_trim_after_turns > 0
        && p.anchor_block_after_turns > 0
        && p.anchor_block_after_turns < p.anchor_trim_after_turns
    {
        r.errors.push(
            "[phases.anchor_block_after_turns] must be >= anchor_trim_after_turns (or 0 to disable)"
                .into(),
        );
    }
    if p.anchor_trim_messages > 100 {
        r.errors
            .push("[phases.anchor_trim_messages] must be between 0 and 100".into());
    }
    if !(1..=50).contains(&p.loop_detection_window_turns) {
        r.errors
            .push("[phases.loop_detection_window_turns] must be between 1 and 50".into());
    }
    if !(100..=30000).contains(&p.preflight_lint_timeout_ms) {
        r.errors
            .push("[phases.preflight_lint_timeout_ms] must be between 100 and 30000".into());
    }
    if !(0.0..=1.0).contains(&p.checkpoint_high_pevg_threshold) {
        r.errors
            .push("[phases.checkpoint_high_pevg_threshold] must be between 0.0 and 1.0".into());
    }
    if !(1..=1000).contains(&p.sim_budget_ms) {
        r.errors
            .push("[phases.sim_budget_ms] must be between 1 and 1000".into());
    }
    if !(1..=20).contains(&p.pevg_window_turns) {
        r.errors
            .push("[phases.pevg_window_turns] must be between 1 and 20".into());
    }
    for (name, v) in [
        ("pevg_healthy_threshold", p.pevg_healthy_threshold),
        ("pevg_nominal_threshold", p.pevg_nominal_threshold),
        ("pevg_degraded_threshold", p.pevg_degraded_threshold),
    ] {
        if !(0.0..=1.0).contains(&v) {
            r.errors
                .push(format!("[phases.{name}] must be between 0.0 and 1.0"));
        }
    }
    if !(p.pevg_degraded_threshold < p.pevg_nominal_threshold
        && p.pevg_nominal_threshold < p.pevg_healthy_threshold)
    {
        r.errors
            .push("[phases] pevg thresholds must satisfy degraded < nominal < healthy".into());
    }
}

fn check_knowledge_and_git(config: &Config, r: &mut ValidationReport) {
    let k = &config.knowledge;
    if !STANDARD_EMBEDDING_DIMS.contains(&k.embedding_dimensions) {
        r.errors.push(format!(
            "[knowledge.embedding_dimensions] must be a standard embedding dimension: 384, 512, 768, 1024, 1536, or 3072. Got {}. This must match your embedding model's output dimensions.",
            k.embedding_dimensions
        ));
    }
    if !(k.bm25_weight > 0.0 && k.bm25_weight < 1.0) {
        r.errors
            .push("[knowledge.bm25_weight] must be between 0.0 and 1.0 (exclusive)".into());
    }
    if !(1..=1000).contains(&k.rrf_k) {
        r.errors
            .push("[knowledge.rrf_k] must be between 1 and 1000".into());
    }
    if !(0.1..=10.0).contains(&k.community_resolution) {
        r.errors
            .push("[knowledge.community_resolution] must be between 0.1 and 10.0".into());
    }
    if !(3..=50).contains(&k.search_result_limit) {
        r.errors
            .push("[knowledge.search_result_limit] must be between 3 and 50".into());
    }
    if !(20..=200).contains(&k.gcd_signature_max_tokens) {
        r.errors
            .push("[knowledge.gcd_signature_max_tokens] must be between 20 and 200".into());
    }
    if !(100..=2000).contains(&k.gcd_body_max_tokens) {
        r.errors
            .push("[knowledge.gcd_body_max_tokens] must be between 100 and 2000".into());
    }
    if !(1000..=20000).contains(&k.gcd_file_max_tokens) {
        r.errors
            .push("[knowledge.gcd_file_max_tokens] must be between 1000 and 20000".into());
    }
    if !(200..=20000).contains(&k.tool_results_slot_tokens) {
        r.errors
            .push("[knowledge.tool_results_slot_tokens] must be between 200 and 20000".into());
    }
    if !(1..=1000).contains(&k.read_cache_max_memory_mb) {
        r.errors
            .push("[knowledge.read_cache_max_memory_mb] must be between 1 and 1000".into());
    }
    if !(50..=5000).contains(&k.watch_debounce_ms) {
        r.errors
            .push("[knowledge.watch_debounce_ms] must be between 50 and 5000".into());
    }
    if !(1..=20).contains(&k.dfpep_within_community_depth) {
        r.errors
            .push("[knowledge.dfpep_within_community_depth] must be between 1 and 20".into());
    }
    if !(0..=10).contains(&k.dfpep_across_community_depth) {
        r.errors
            .push("[knowledge.dfpep_across_community_depth] must be between 0 and 10".into());
    }
    if !(1..=1000).contains(&k.dfpep_hub_threshold) {
        r.errors
            .push("[knowledge.dfpep_hub_threshold] must be between 1 and 1000".into());
    }
    if !(2..=20).contains(&k.community_detection_min_size) {
        r.errors
            .push("[knowledge.community_detection_min_size] must be between 2 and 20".into());
    }
    for lang in &k.index_languages {
        if !SUPPORTED_LANGUAGES.contains(&lang.as_str()) {
            r.warnings.push(format!(
                "[knowledge.index_languages] contains unsupported language '{lang}'. Supported: {}",
                SUPPORTED_LANGUAGES.join(", ")
            ));
        }
    }

    let g = &config.git;
    if g.protected_branches.is_empty() {
        r.errors
            .push("[git.protected_branches] must not be empty".into());
    }
    let mut seen = std::collections::HashSet::new();
    for entry in &g.protected_branches {
        if entry.trim().is_empty() || entry.contains(char::is_whitespace) {
            r.errors.push(format!(
                "[git.protected_branches] entries must be non-empty strings without spaces. Invalid entry: '{entry}'"
            ));
        }
        if !seen.insert(entry.as_str()) {
            r.warnings.push(format!(
                "[git.protected_branches] duplicate entry '{entry}'"
            ));
        }
    }
    if !(50..=5000).contains(&g.max_pr_lines) {
        r.errors
            .push("[git.max_pr_lines] must be between 50 and 5000".into());
    }
    if g.branch_prefix.is_empty()
        || g.branch_prefix.contains(char::is_whitespace)
        || !(g.branch_prefix.ends_with('/') || g.branch_prefix.ends_with('-'))
    {
        r.errors
            .push("[git.branch_prefix] must be non-empty and end with '/' or '-'".into());
    }
}

fn check_verification(config: &Config, r: &mut ValidationReport) {
    let v = &config.verification;
    if !(5..=300).contains(&v.mutation_timeout_seconds) {
        r.errors
            .push("[verification.mutation_timeout_seconds] must be between 5 and 300".into());
    }
    if !(0.0..=0.5).contains(&v.holdout_fraction) {
        r.errors
            .push("[verification.holdout_fraction] must be between 0.0 and 0.5".into());
    }
    if !(1..=5).contains(&v.flaky_rerun_count) {
        r.errors
            .push("[verification.flaky_rerun_count] must be between 1 and 5".into());
    }
    if !(5..=300).contains(&v.stress_test_duration_seconds) {
        r.errors
            .push("[verification.stress_test_duration_seconds] must be between 5 and 300".into());
    }
    if !(2..=100).contains(&v.stress_test_multiplier) {
        r.errors
            .push("[verification.stress_test_multiplier] must be between 2 and 100".into());
    }
}

fn check_tools_security_mcp(
    config: &Config,
    browser_compiled: bool,
    axe_available: bool,
    r: &mut ValidationReport,
) {
    let t = &config.tools;
    if t.browser_enabled && !browser_compiled {
        r.errors.push("[tools.browser_enabled] is true but the agent binary was not compiled with --features browser. Rebuild with: cargo build --features browser".into());
    }
    if t.browser_enabled {
        if let Some(path) = &t.browser_path {
            if !std::path::Path::new(path).exists() {
                r.errors.push(format!(
                    "[tools.browser_path] '{path}' does not exist. Leave unset for auto-detection or provide the correct path to chromium/chrome."
                ));
            }
        }
    }
    if let Some(url) = &t.storybook_url {
        match Url::parse(url) {
            Ok(u) if u.scheme() == "http" || u.scheme() == "https" => {}
            _ => r.errors.push(format!(
                "[tools.storybook_url] must be a valid HTTP URL (got '{url}')"
            )),
        }
    }
    if t.accessibility_check && !axe_available {
        r.warnings.push("[tools.accessibility_check] is true but axe-cli is not in PATH. Install with: npm install -g axe-cli. Accessibility checks will be skipped.".into());
    }
    if !t.supply_chain_audit {
        r.warnings.push("WARNING: [tools.supply_chain_audit] is false. Package installations will not be audited for CVEs, typosquatting, or license compatibility. Only disable this in airgapped environments with pre-vetted dependencies.".into());
    }

    let s = &config.security;
    for eco in &s.audit_ecosystems {
        if !SUPPORTED_ECOSYSTEMS.contains(&eco.as_str()) {
            r.errors.push(format!(
                "[security.audit_ecosystems] contains unknown ecosystem '{eco}'. Supported: cargo, pip, npm, yarn, pnpm, gem, go"
            ));
        }
    }
    for lic in &s.license_blocklist {
        if lic.trim().is_empty() || lic.contains(char::is_whitespace) {
            r.warnings.push(format!(
                "[security.license_blocklist] '{lic}' may not be a valid SPDX identifier. Valid identifiers are case-sensitive. See https://spdx.org/licenses/"
            ));
        }
    }
    if !(0.0..=10.0).contains(&s.min_cvss_to_block) {
        r.errors
            .push("[security.min_cvss_to_block] must be between 0.0 and 10.0".into());
    }
    if !(1..=30).contains(&s.vuln_cache_days) {
        r.errors
            .push("[security.vuln_cache_days] must be between 1 and 30".into());
    }
    if s.ci_mode_tier2_default != "deny" && s.ci_mode_tier2_default != "allow" {
        r.errors
            .push("[security.ci_mode_tier2_default] must be \"deny\" or \"allow\"".into());
    }

    let m = &config.mcp;
    if !(1024..=65535).contains(&m.port) {
        r.errors
            .push("[mcp.port] must be between 1024 and 65535".into());
    }
    match m.bind_address.parse::<std::net::IpAddr>() {
        Ok(ip) if ip.is_unspecified() => r.warnings.push(format!(
            "[mcp.bind_address] is set to '{}', which makes the MCP server accessible on all network interfaces. Consider using '127.0.0.1' for local-only access.",
            m.bind_address
        )),
        Ok(_) => {}
        Err(_) => r.errors.push(format!(
            "[mcp.bind_address] must be a valid IPv4 or IPv6 address (got '{}')",
            m.bind_address
        )),
    }
    if m.transport == McpTransport::Stdio && (m.port != 3000 || m.bind_address != "127.0.0.1") {
        r.infos
            .push("[mcp] port and bind_address are unused while transport is 'stdio'".into());
    }
}

/// True when an executable named `axe` or `axe-cli` exists in PATH.
pub fn axe_in_path() -> bool {
    let Some(paths) = std::env::var_os("PATH") else {
        return false;
    };
    for dir in std::env::split_paths(&paths) {
        for name in ["axe", "axe-cli"] {
            if dir.join(name).is_file() {
                return true;
            }
            if cfg!(windows) && dir.join(format!("{name}.exe")).is_file() {
                return true;
            }
        }
    }
    false
}
