use std::fs;
use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::time::Duration;

use url::Url;

use super::gitignore::ensure_gitignore;
use super::init_render::render_default_config;
use super::{ensure_agent_dirs, parse_str, validate, Config, ConfigError, DEFAULT_CONFIG_REL_PATH};

/// Probe Ollama `/api/tags` with a short timeout. Returns model names if reachable.
pub fn probe_ollama_models(host: &str) -> Option<Vec<String>> {
    let url = Url::parse(host).ok()?;
    let domain = url.host_str()?;
    let port = url.port_or_known_default()?;
    let addr = (domain, port).to_socket_addrs().ok()?.next()?;
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_secs(1)).ok()?;
    stream.set_read_timeout(Some(Duration::from_secs(1))).ok()?;
    stream
        .set_write_timeout(Some(Duration::from_secs(1)))
        .ok()?;
    let request =
        format!("GET /api/tags HTTP/1.1\r\nHost: {domain}:{port}\r\nConnection: close\r\n\r\n");
    stream.write_all(request.as_bytes()).ok()?;
    let mut raw = String::new();
    stream.read_to_string(&mut raw).ok()?;
    let body = raw.split("\r\n\r\n").nth(1)?;
    let value: serde_json::Value = serde_json::from_str(body).ok()?;
    let models = value.get("models")?.as_array()?;
    Some(
        models
            .iter()
            .filter_map(|m| m.get("name")?.as_str().map(|s| s.to_string()))
            .collect(),
    )
}

/// Detect project package ecosystems from common manifest files.
pub fn detect_ecosystems(root: &Path) -> Vec<String> {
    let mut found = Vec::new();
    if root.join("Cargo.toml").is_file() {
        found.push("cargo".to_string());
    }
    if root.join("requirements.txt").is_file() || root.join("pyproject.toml").is_file() {
        found.push("pip".to_string());
    }
    if root.join("package.json").is_file() {
        found.push("npm".to_string());
    }
    if root.join("go.mod").is_file() {
        found.push("go".to_string());
    }
    if root.join("Gemfile").is_file() {
        found.push("gem".to_string());
    }
    found
}

/// Run `agent config init`: write a commented default config, with backup.
///
/// `overwrite` is passed by the CLI after asking the user.
pub fn init_config_file(
    root: &Path,
    overwrite: bool,
) -> Result<(PathBuf, Vec<String>, Vec<String>), ConfigError> {
    ensure_agent_dirs(root)?;
    let path = root.join(DEFAULT_CONFIG_REL_PATH);
    if path.exists() {
        if !overwrite {
            return Err(ConfigError::Io(format!(
                "{} already exists; pass overwrite consent to replace it",
                path.display()
            )));
        }
        let backup = root.join(".agent/config.toml.backup");
        fs::copy(&path, &backup)
            .map_err(|e| ConfigError::Io(format!("{}: {e}", backup.display())))?;
    }

    let config = Config::default();
    let detected_models = probe_ollama_models(&config.ollama.host).unwrap_or_default();
    let ecosystems = detect_ecosystems(root);
    let text = render_default_config(&config, &detected_models, &ecosystems);
    fs::write(&path, text).map_err(|e| ConfigError::Io(format!("{}: {e}", path.display())))?;

    // Validate the generated file by parsing it back.
    let text = fs::read_to_string(&path).map_err(|e| ConfigError::Io(e.to_string()))?;
    let parsed = parse_str(&text)?;
    let report = validate(&parsed);
    if !report.errors.is_empty() {
        return Err(ConfigError::Invalid(report.errors));
    }
    ensure_gitignore(root)?;

    Ok((path, detected_models, ecosystems))
}
