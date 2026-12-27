use super::{apply_env, parse_str, render_default_config, validate, validate_with_env};
use super::{ensure_gitignore, Config, ConfigError, McpTransport, GITIGNORE_ENTRIES};

#[test]
fn defaults_are_valid() {
    let report = validate(&Config::default());
    assert!(report.errors.is_empty(), "errors: {:?}", report.errors);
    assert!(
        report.warnings.is_empty(),
        "warnings: {:?}",
        report.warnings
    );
}

#[test]
fn partial_toml_overrides_only_given_fields() {
    let cfg = parse_str("[ollama]\nhost = \"http://other:11434/\"\n").unwrap();
    assert_eq!(cfg.ollama.host, "http://other:11434");
    assert_eq!(cfg.ollama.timeout_seconds, 120);
    assert_eq!(cfg.budget.simple_task_tokens, 15000);
    assert_eq!(cfg.mcp.port, 3000);
}

#[test]
fn type_error_is_reported() {
    let err = parse_str("[ollama]\ntimeout_seconds = \"fast\"\n").unwrap_err();
    let msg = err.to_string();
    assert!(msg.contains("parse error"), "{msg}");
    assert!(msg.contains("timeout_seconds"), "{msg}");
}

#[test]
fn logical_error_on_budget_order() {
    let cfg = parse_str("[budget]\nmoderate_task_tokens = 12000\n").unwrap();
    let report = validate(&cfg);
    assert!(report
        .errors
        .iter()
        .any(|e| e.contains("[budget.moderate_task_tokens]")));
}

#[test]
fn supply_chain_false_warns() {
    let cfg = parse_str("[tools]\nsupply_chain_audit = false\n").unwrap();
    let report = validate(&cfg);
    assert!(report.errors.is_empty());
    assert!(report
        .warnings
        .iter()
        .any(|w| w.contains("[tools.supply_chain_audit] is false")));
}

#[test]
fn env_override_changes_ollama_host() {
    let mut cfg = Config::default();
    let lookup = |section: &str, key: &str| -> Option<String> {
        if section == "OLLAMA" && key == "HOST" {
            Some("http://other:11434".into())
        } else if section == "MCP" && key == "PORT" {
            Some("8080".into())
        } else {
            None
        }
    };
    apply_env(&mut cfg, &lookup).unwrap();
    assert_eq!(cfg.ollama.host, "http://other:11434");
    assert_eq!(cfg.mcp.port, 8080);
    assert!(validate(&cfg).errors.is_empty());
}

#[test]
fn env_bad_value_is_env_error() {
    let mut cfg = Config::default();
    let lookup = |section: &str, key: &str| -> Option<String> {
        if section == "OLLAMA" && key == "MAX_RETRIES" {
            Some("many".into())
        } else {
            None
        }
    };
    assert!(matches!(
        apply_env(&mut cfg, &lookup),
        Err(ConfigError::Env(_))
    ));
}

#[test]
fn invalid_host_and_ecosystem_fail() {
    let cfg =
        parse_str("[ollama]\nhost = \"not a url\"\n[security]\naudit_ecosystems = [\"maven\"]\n")
            .unwrap();
    let report = validate(&cfg);
    assert!(report.errors.iter().any(|e| e.contains("[ollama.host]")));
    assert!(report
        .errors
        .iter()
        .any(|e| e.contains("unknown ecosystem 'maven'")));
}

#[test]
fn generated_config_roundtrips_to_defaults() {
    let text = render_default_config(&Config::default(), &[], &[]);
    let parsed = parse_str(&text).unwrap();
    assert_eq!(parsed, Config::default());
    assert!(validate(&parsed).errors.is_empty());
}

#[test]
fn mcp_transport_is_case_insensitive() {
    let cfg = parse_str("[mcp]\ntransport = \"HTTP\"\nport = 8080\n").unwrap();
    assert_eq!(cfg.mcp.transport, McpTransport::Http);
    assert!(validate(&cfg).errors.is_empty());
    assert!(parse_str("[mcp]\ntransport = \"grpc\"\n").is_err());
}

#[test]
fn browser_enabled_requires_feature() {
    let cfg = parse_str("[tools]\nbrowser_enabled = true\n").unwrap();
    let report = validate_with_env(&cfg, false, true);
    assert!(report
        .errors
        .iter()
        .any(|e| e.contains("--features browser")));
}

#[test]
fn stdio_with_http_port_adds_info() {
    let cfg = parse_str("[mcp]\nport = 4444\n").unwrap();
    let report = validate(&cfg);
    assert!(report.errors.is_empty());
    assert!(report
        .infos
        .iter()
        .any(|i| i.contains("unused while transport")));
}

#[test]
fn gitignore_entries_are_added_once_and_keep_config() {
    let dir = std::env::temp_dir().join(format!(
        "agent-gitignore-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join(".gitignore"), "/target/\n.agent/agent.db\n").unwrap();

    ensure_gitignore(&dir).unwrap();
    let first = std::fs::read_to_string(dir.join(".gitignore")).unwrap();
    for entry in GITIGNORE_ENTRIES {
        let count = first.lines().filter(|line| line == entry).count();
        assert!(count >= 1, "missing {entry}");
    }
    assert_eq!(first.lines().filter(|l| *l == ".agent/agent.db").count(), 1);
    assert!(!first.lines().any(|l| l == ".agent/config.toml"));

    ensure_gitignore(&dir).unwrap();
    let second = std::fs::read_to_string(dir.join(".gitignore")).unwrap();
    assert_eq!(first, second);
    std::fs::remove_dir_all(dir).ok();
}
