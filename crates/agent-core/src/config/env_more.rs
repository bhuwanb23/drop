use super::env_macros::{set_env, set_env_opt_string, split_list};
use super::{Config, ConfigError};

pub(super) fn apply_knowledge(
    cfg: &mut Config,
    lookup: &dyn Fn(&str, &str) -> Option<String>,
) -> Result<(), ConfigError> {
    set_env!(
        lookup,
        "KNOWLEDGE",
        "EMBEDDING_DIMENSIONS",
        cfg.knowledge.embedding_dimensions
    );
    set_env!(
        lookup,
        "KNOWLEDGE",
        "BM25_WEIGHT",
        cfg.knowledge.bm25_weight
    );
    set_env!(lookup, "KNOWLEDGE", "RRF_K", cfg.knowledge.rrf_k);
    set_env!(
        lookup,
        "KNOWLEDGE",
        "COMMUNITY_COHERENCE_BONUS",
        cfg.knowledge.community_coherence_bonus
    );
    set_env!(
        lookup,
        "KNOWLEDGE",
        "COMMUNITY_RESOLUTION",
        cfg.knowledge.community_resolution
    );
    set_env!(
        lookup,
        "KNOWLEDGE",
        "SEARCH_RESULT_LIMIT",
        cfg.knowledge.search_result_limit
    );
    set_env!(
        lookup,
        "KNOWLEDGE",
        "GCD_SIGNATURE_MAX_TOKENS",
        cfg.knowledge.gcd_signature_max_tokens
    );
    set_env!(
        lookup,
        "KNOWLEDGE",
        "GCD_BODY_MAX_TOKENS",
        cfg.knowledge.gcd_body_max_tokens
    );
    set_env!(
        lookup,
        "KNOWLEDGE",
        "GCD_FILE_MAX_TOKENS",
        cfg.knowledge.gcd_file_max_tokens
    );
    set_env!(
        lookup,
        "KNOWLEDGE",
        "TOOL_RESULTS_SLOT_TOKENS",
        cfg.knowledge.tool_results_slot_tokens
    );
    set_env!(
        lookup,
        "KNOWLEDGE",
        "READ_CACHE_MAX_MEMORY_MB",
        cfg.knowledge.read_cache_max_memory_mb
    );
    set_env!(
        lookup,
        "KNOWLEDGE",
        "WATCH_DEBOUNCE_MS",
        cfg.knowledge.watch_debounce_ms
    );
    set_env!(
        lookup,
        "KNOWLEDGE",
        "DFPEP_WITHIN_COMMUNITY_DEPTH",
        cfg.knowledge.dfpep_within_community_depth
    );
    set_env!(
        lookup,
        "KNOWLEDGE",
        "DFPEP_ACROSS_COMMUNITY_DEPTH",
        cfg.knowledge.dfpep_across_community_depth
    );
    set_env!(
        lookup,
        "KNOWLEDGE",
        "DFPEP_HUB_THRESHOLD",
        cfg.knowledge.dfpep_hub_threshold
    );
    set_env!(
        lookup,
        "KNOWLEDGE",
        "REINDEX_ON_CHANGE",
        cfg.knowledge.reindex_on_change
    );
    set_env!(
        lookup,
        "KNOWLEDGE",
        "COMMUNITY_DETECTION_MIN_SIZE",
        cfg.knowledge.community_detection_min_size
    );
    if let Some(raw) = lookup("KNOWLEDGE", "INDEX_LANGUAGES") {
        cfg.knowledge.index_languages = split_list(raw);
    }
    Ok(())
}

pub(super) fn apply_git(
    cfg: &mut Config,
    lookup: &dyn Fn(&str, &str) -> Option<String>,
) -> Result<(), ConfigError> {
    if let Some(raw) = lookup("GIT", "PROTECTED_BRANCHES") {
        cfg.git.protected_branches = split_list(raw);
    }
    set_env!(
        lookup,
        "GIT",
        "REQUIRE_CONVENTIONAL_COMMITS",
        cfg.git.require_conventional_commits
    );
    set_env!(lookup, "GIT", "MAX_PR_LINES", cfg.git.max_pr_lines);
    set_env!(
        lookup,
        "GIT",
        "AUTO_CREATE_FEATURE_BRANCH",
        cfg.git.auto_create_feature_branch
    );
    set_env!(lookup, "GIT", "BRANCH_PREFIX", cfg.git.branch_prefix);
    set_env!(lookup, "GIT", "INJECT_COAUTHOR", cfg.git.inject_coauthor);
    set_env!(lookup, "GIT", "SQUASH_BEFORE_PR", cfg.git.squash_before_pr);
    Ok(())
}

pub(super) fn apply_verification(
    cfg: &mut Config,
    lookup: &dyn Fn(&str, &str) -> Option<String>,
) -> Result<(), ConfigError> {
    set_env!(
        lookup,
        "VERIFICATION",
        "RUN_FULL_SUITE_ON_COMPLETE",
        cfg.verification.run_full_suite_on_complete
    );
    set_env!(
        lookup,
        "VERIFICATION",
        "MUTATION_SANITY_CHECK",
        cfg.verification.mutation_sanity_check
    );
    set_env!(
        lookup,
        "VERIFICATION",
        "MUTATION_TIMEOUT_SECONDS",
        cfg.verification.mutation_timeout_seconds
    );
    set_env!(
        lookup,
        "VERIFICATION",
        "HOLDOUT_FRACTION",
        cfg.verification.holdout_fraction
    );
    set_env!(
        lookup,
        "VERIFICATION",
        "FLAKY_RERUN_COUNT",
        cfg.verification.flaky_rerun_count
    );
    set_env!(
        lookup,
        "VERIFICATION",
        "STRESS_TEST_DURATION_SECONDS",
        cfg.verification.stress_test_duration_seconds
    );
    set_env!(
        lookup,
        "VERIFICATION",
        "STRESS_TEST_MULTIPLIER",
        cfg.verification.stress_test_multiplier
    );
    Ok(())
}

pub(super) fn apply_tools(
    cfg: &mut Config,
    lookup: &dyn Fn(&str, &str) -> Option<String>,
) -> Result<(), ConfigError> {
    set_env!(
        lookup,
        "TOOLS",
        "BROWSER_ENABLED",
        cfg.tools.browser_enabled
    );
    set_env_opt_string!(lookup, "TOOLS", "BROWSER_PATH", cfg.tools.browser_path);
    set_env_opt_string!(lookup, "TOOLS", "STORYBOOK_URL", cfg.tools.storybook_url);
    set_env!(
        lookup,
        "TOOLS",
        "ACCESSIBILITY_CHECK",
        cfg.tools.accessibility_check
    );
    set_env!(
        lookup,
        "TOOLS",
        "CONCURRENCY_ANALYSIS",
        cfg.tools.concurrency_analysis
    );
    set_env!(
        lookup,
        "TOOLS",
        "SUPPLY_CHAIN_AUDIT",
        cfg.tools.supply_chain_audit
    );
    Ok(())
}

pub(super) fn apply_security(
    cfg: &mut Config,
    lookup: &dyn Fn(&str, &str) -> Option<String>,
) -> Result<(), ConfigError> {
    if let Some(raw) = lookup("SECURITY", "AUDIT_ECOSYSTEMS") {
        cfg.security.audit_ecosystems = split_list(raw);
    }
    if let Some(raw) = lookup("SECURITY", "LICENSE_BLOCKLIST") {
        cfg.security.license_blocklist = split_list(raw);
    }
    set_env!(
        lookup,
        "SECURITY",
        "MIN_CVSS_TO_BLOCK",
        cfg.security.min_cvss_to_block
    );
    set_env!(
        lookup,
        "SECURITY",
        "VULN_CACHE_DAYS",
        cfg.security.vuln_cache_days
    );
    set_env!(
        lookup,
        "SECURITY",
        "CI_MODE_TIER2_DEFAULT",
        cfg.security.ci_mode_tier2_default
    );
    Ok(())
}
