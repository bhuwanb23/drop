//! HTTP health check against Ollama: `GET /api/version` then `GET /api/tags`
//! with reqwest-blocking and the guide's failure-classification tree.
//!
//! Fatal failures (unreachable, wrong service, parse errors) stop at the
//! first failing probe. `VersionTooOld` is warning-class: the check
//! continues and the capability assessment degrades instead of failing.

use std::time::{Duration, Instant};

use agent_core::config::OllamaConfig;

use super::{
    assess_capability, missing_required_models, normalize_model_name, version_adequate,
    OllamaCapability, OllamaFailureReason, OllamaModel, OllamaState, REQUIRED_VERSION,
};

/// Production version-probe timeout.
pub const VERSION_TIMEOUT: Duration = Duration::from_secs(3);
/// Production tags-probe timeout.
pub const TAGS_TIMEOUT: Duration = Duration::from_secs(5);

/// Process-wide shared client: building a reqwest client loads the OS TLS
/// trust store (slow on Windows), so it must not happen per check. Per-request
/// `.timeout(...)` still applies; `Client` is thread-safe by design.
fn http_client() -> Option<&'static reqwest::blocking::Client> {
    static CLIENT: std::sync::OnceLock<Option<reqwest::blocking::Client>> =
        std::sync::OnceLock::new();
    CLIENT
        .get_or_init(|| reqwest::blocking::Client::builder().build().ok())
        .as_ref()
}

fn elapsed_ms(started: Instant) -> u64 {
    u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX)
}

/// State for a check that never got usable answers from `/api/version`
/// (or could not even build the HTTP client).
fn failed_state(
    host: &str,
    reason: OllamaFailureReason,
    version: Option<String>,
    adequate: bool,
    started: Instant,
) -> OllamaState {
    OllamaState {
        reachable: false,
        version,
        version_adequate: adequate,
        host: host.to_string(),
        models: Vec::new(),
        embedding_models: Vec::new(),
        generative_models: Vec::new(),
        capability: OllamaCapability::Unavailable,
        failure_reason: Some(reason),
        check_duration_ms: elapsed_ms(started),
        missing_required_models: Vec::new(),
        warnings: Vec::new(),
    }
}

/// Probe Ollama at `host` and classify the outcome into an [`OllamaState`].
///
/// `version_timeout`/`tags_timeout` are injectable so tests can use short
/// timeouts against a hanging mock server; production callers pass
/// [`VERSION_TIMEOUT`] and [`TAGS_TIMEOUT`].
pub fn run_health_check(
    host: &str,
    version_timeout: Duration,
    tags_timeout: Duration,
    config: &OllamaConfig,
) -> OllamaState {
    let started = Instant::now();
    let base = host.trim_end_matches('/');
    let Some(client) = http_client() else {
        return failed_state(
            host,
            OllamaFailureReason::ParseError {
                message: "could not build HTTP client".into(),
            },
            None,
            false,
            started,
        );
    };

    // Probe 1: /api/version.
    let version_url = format!("{base}/api/version");
    let version_string = match client.get(&version_url).timeout(version_timeout).send() {
        Ok(response) if !response.status().is_success() => {
            return failed_state(
                host,
                OllamaFailureReason::WrongService,
                None,
                false,
                started,
            );
        }
        Ok(response) => match response.json::<serde_json::Value>() {
            Ok(body) => match body.get("version").and_then(|v| v.as_str()) {
                Some(version) => version.to_string(),
                None => {
                    // Valid JSON without a version field: something else is
                    // listening on this port (guide test 4).
                    return failed_state(
                        host,
                        OllamaFailureReason::WrongService,
                        None,
                        false,
                        started,
                    );
                }
            },
            Err(_) => {
                return failed_state(
                    host,
                    OllamaFailureReason::WrongService,
                    None,
                    false,
                    started,
                );
            }
        },
        Err(err) if err.is_timeout() => {
            return failed_state(
                host,
                OllamaFailureReason::ConnectionTimeout {
                    host: host.to_string(),
                },
                None,
                false,
                started,
            );
        }
        Err(err) if err.is_connect() => {
            return failed_state(
                host,
                OllamaFailureReason::ConnectionRefused,
                None,
                false,
                started,
            );
        }
        Err(err) => {
            return failed_state(
                host,
                OllamaFailureReason::ParseError {
                    message: format!("/api/version request failed: {err}"),
                },
                None,
                false,
                started,
            );
        }
    };

    let adequate = version_adequate(&version_string);
    let mut warnings: Vec<String> = Vec::new();
    let mut failure_reason: Option<OllamaFailureReason> = None;
    if !adequate {
        failure_reason = Some(OllamaFailureReason::VersionTooOld {
            actual: version_string.clone(),
            required: REQUIRED_VERSION.to_string(),
        });
        warnings.push(format!(
            "Ollama version {version_string} is older than the required minimum \
             {REQUIRED_VERSION} — streaming tool calls and multi-input embeddings \
             may be unavailable"
        ));
    }

    // Probe 2: /api/tags.
    let tags_url = format!("{base}/api/tags");
    let tags_body = match client.get(&tags_url).timeout(tags_timeout).send() {
        Ok(response) if !response.status().is_success() => {
            let status = response.status();
            return failed_state(
                host,
                OllamaFailureReason::ParseError {
                    message: format!("/api/tags returned HTTP {status}"),
                },
                Some(version_string),
                adequate,
                started,
            );
        }
        Ok(response) => match response.json::<serde_json::Value>() {
            Ok(body) => body,
            Err(err) => {
                return failed_state(
                    host,
                    OllamaFailureReason::ParseError {
                        message: format!("/api/tags returned invalid JSON: {err}"),
                    },
                    Some(version_string),
                    adequate,
                    started,
                );
            }
        },
        Err(err) => {
            return failed_state(
                host,
                OllamaFailureReason::ParseError {
                    message: format!("/api/tags request failed: {err}"),
                },
                Some(version_string),
                adequate,
                started,
            );
        }
    };
    let Some(tag_entries) = tags_body.get("models").and_then(|v| v.as_array()) else {
        return failed_state(
            host,
            OllamaFailureReason::ParseError {
                message: "/api/tags response has no 'models' array".into(),
            },
            Some(version_string),
            adequate,
            started,
        );
    };
    let models: Vec<OllamaModel> = tag_entries
        .iter()
        .filter_map(OllamaModel::from_tag)
        .collect();
    let embedding_models: Vec<String> = models
        .iter()
        .filter(|m| m.is_embedding_model)
        .map(|m| m.name.clone())
        .collect();
    let generative_models: Vec<String> = models
        .iter()
        .filter(|m| !m.is_embedding_model)
        .map(|m| m.name.clone())
        .collect();

    let available_names: Vec<String> = models
        .iter()
        .map(|m| normalize_model_name(&m.name))
        .collect();
    let missing = missing_required_models(config, &available_names);
    for name in &missing {
        warnings.push(format!(
            "Required model '{name}' is configured but not pulled locally — run: ollama pull {name}"
        ));
    }
    if let Some(smallest) = models
        .iter()
        .filter(|m| !m.is_embedding_model)
        .map(|m| m.parameter_count_billions)
        .reduce(f32::min)
    {
        if smallest > 0.0 && smallest < 1.0 {
            warnings.push(format!(
                "Smallest generative model is only {smallest:.1}B parameters — \
                 quality may be insufficient for coding tasks"
            ));
        }
    }

    let capability = assess_capability(true, &models, &warnings);
    OllamaState {
        reachable: true,
        version: Some(version_string),
        version_adequate: adequate,
        host: host.to_string(),
        models,
        embedding_models,
        generative_models,
        capability,
        failure_reason,
        check_duration_ms: elapsed_ms(started),
        missing_required_models: missing,
        warnings,
    }
}
