//! JSON Schema derivation cache + compression (sub-phase 2.5).
//!
//! The full schema is derived from the `Validated*` Rust types via
//! schemars (in agent-core, next to the types) and memoized for the
//! process lifetime. The compressed form is what gets sent as Ollama's
//! `format` parameter: pure-metadata keys (`$schema`, `title`,
//! `description`, `examples`) are stripped recursively — they guide
//! humans, not constrained decoding. `definitions`/`$defs` are kept:
//! removing them would leave `$ref`s dangling.

use std::sync::OnceLock;

use agent_core::types::validated_plan_schema;
use serde_json::Value;

/// Minimum Ollama version whose `format` accepts a JSON Schema object
/// (constrained decoding); older versions get `"format": "json"`.
pub const SCHEMA_MODE_MIN_VERSION: (u32, u32, u32) = (0, 5, 0);

/// Metadata keys removed by compression.
const STRIPPED_KEYS: [&str; 4] = ["$schema", "title", "description", "examples"];

/// The full derived schema, generated once and cached for the process.
pub fn full_schema() -> &'static Value {
    static FULL: OnceLock<Value> = OnceLock::new();
    FULL.get_or_init(validated_plan_schema)
}

/// The compressed schema sent to Ollama, generated once and cached.
pub fn compressed_schema() -> &'static Value {
    static COMPRESSED: OnceLock<Value> = OnceLock::new();
    COMPRESSED.get_or_init(|| compress(full_schema()))
}

/// Recursively strip metadata keys from a schema value.
fn compress(value: &Value) -> Value {
    match value {
        Value::Object(map) => {
            let kept = map
                .iter()
                .filter(|(key, _)| !STRIPPED_KEYS.contains(&key.as_str()))
                .map(|(key, val)| (key.clone(), compress(val)))
                .collect();
            Value::Object(kept)
        }
        Value::Array(items) => Value::Array(items.iter().map(compress).collect()),
        other => other.clone(),
    }
}

/// Whether the given parsed Ollama version supports schema-mode format.
pub fn schema_mode_supported(version: (u32, u32, u32)) -> bool {
    version >= SCHEMA_MODE_MIN_VERSION
}

/// Byte length of the compressed schema as serialized JSON (for logs
/// and token-budget accounting of the PLAN request overhead).
pub fn compressed_schema_len() -> usize {
    compressed_schema().to_string().len()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compressed_schema_strips_metadata_recursively() {
        let compressed = compressed_schema().to_string();
        assert!(
            !compressed.contains("\"title\""),
            "title leaked: {compressed}"
        );
        assert!(!compressed.contains("\"$schema\""));
        assert!(!compressed.contains("\"description\""));
        // Structure must survive: root type + required fields remain.
        let value = compressed_schema();
        assert_eq!(value["type"], "object");
        let required = value["required"].as_array().expect("required array");
        assert!(required.iter().any(|v| v == "nodes"));
        assert!(required.iter().any(|v| v == "topological_order"));
    }

    #[test]
    fn version_gate_boundaries() {
        assert!(schema_mode_supported((0, 5, 0)));
        assert!(schema_mode_supported((0, 17, 3)));
        assert!(schema_mode_supported((1, 0, 0)));
        assert!(!schema_mode_supported((0, 4, 1)));
        assert!(!schema_mode_supported((0, 0, 0)));
    }
}
