//! Keep project-specific `.agent/` runtime data out of version control.

use std::fs;
use std::path::Path;

use super::ConfigError;

/// Entries that `agent config init` adds to the project `.gitignore`.
///
/// `.agent/config.toml` is deliberately absent: it is shared project config.
pub const GITIGNORE_ENTRIES: &[&str] = &[
    ".agent/agent.db",
    ".agent/agent.db-wal",
    ".agent/agent.db-shm",
    ".agent/scratchpad/",
    ".agent/models/",
    ".agent/checkpoints/",
    ".agent/search_index/",
    ".agent/config.toml.backup",
];

/// Create or append the agent runtime entries without duplicates.
pub fn ensure_gitignore(root: &Path) -> Result<(), ConfigError> {
    let path = root.join(".gitignore");
    let mut text = match fs::read_to_string(&path) {
        Ok(existing) => existing,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(err) => return Err(ConfigError::Io(format!("{}: {err}", path.display()))),
    };
    let existing: Vec<&str> = text.lines().map(str::trim).collect();
    let missing: Vec<&str> = GITIGNORE_ENTRIES
        .iter()
        .copied()
        .filter(|entry| !existing.contains(entry))
        .collect();
    if missing.is_empty() {
        return Ok(());
    }
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
    for entry in missing {
        text.push_str(entry);
        text.push('\n');
    }
    fs::write(&path, text).map_err(|err| ConfigError::Io(format!("{}: {err}", path.display())))
}
