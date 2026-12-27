macro_rules! set_env {
    ($lookup:expr, $section:literal, $key:literal, $field:expr) => {{
        if let Some(raw) = $lookup($section, $key) {
            $field = raw.parse().map_err(|_| {
                ConfigError::Env(format!(
                    "AGENT_{}_{} has invalid value '{raw}'",
                    $section.to_uppercase(),
                    $key.to_uppercase()
                ))
            })?;
        }
    }};
}

macro_rules! set_env_opt_string {
    ($lookup:expr, $section:literal, $key:literal, $field:expr) => {{
        if let Some(raw) = $lookup($section, $key) {
            $field = Some(raw);
        }
    }};
}

pub(super) use set_env;
pub(super) use set_env_opt_string;

pub(super) fn split_list(raw: String) -> Vec<String> {
    raw.split(',')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect()
}
