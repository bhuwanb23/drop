//! Argument validation (TRL Stage 1, sub-phase 2.4): required params,
//! JSON types, enum membership, integer ranges. Failures are correction
//! messages for the model, never agent errors.

use serde_json::Value;

use crate::ollama::llm::{ParamType, ToolDefinition};

/// One validation failure with a model-facing correction suggestion.
#[derive(Debug, Clone, PartialEq)]
pub struct ValidationFailure {
    pub parameter: String,
    pub expected: String,
    pub actual: String,
    pub message: String,
    pub suggestion: String,
}

fn json_type_name(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(number) => {
            if number.is_f64() {
                "number"
            } else {
                "integer"
            }
        }
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}

fn type_matches(expected: ParamType, value: &Value) -> bool {
    match expected {
        ParamType::String => value.is_string(),
        ParamType::Integer => value.as_i64().is_some() || value.as_u64().is_some(),
        ParamType::Number => value.is_number(),
        ParamType::Boolean => value.is_boolean(),
        ParamType::Array => value.is_array(),
        ParamType::Object => value.is_object(),
    }
}

fn example_for(param_name: &str, expected: ParamType, maximum: Option<i64>) -> String {
    match expected {
        ParamType::String => format!("{param_name}: \"example\""),
        ParamType::Integer => {
            let example = maximum.unwrap_or(1);
            format!("{param_name}: {example}")
        }
        ParamType::Number => format!("{param_name}: 1.5"),
        ParamType::Boolean => format!("{param_name}: true"),
        ParamType::Array => format!("{param_name}: []"),
        ParamType::Object => format!("{param_name}: {{}}"),
    }
}

/// Validate `arguments` against the tool definition. Returns the first
/// failure found (required → type → enum → range, per parameter).
pub fn validate_args(def: &ToolDefinition, arguments: &Value) -> Result<(), ValidationFailure> {
    let Some(object) = arguments.as_object() else {
        return Err(ValidationFailure {
            parameter: "(arguments)".to_string(),
            expected: "object".to_string(),
            actual: json_type_name(arguments).to_string(),
            message: format!(
                "Arguments for tool '{}' must be a JSON object, got {}",
                def.name,
                json_type_name(arguments)
            ),
            suggestion: format!("Call {} with an arguments object", def.name),
        });
    };
    for required in &def.parameters.required {
        if !object.contains_key(required) {
            let param = def
                .parameters
                .properties
                .iter()
                .find(|p| &p.name == required);
            let (expected, suggestion) = match param {
                Some(param) => (
                    param.param_type.as_str().to_string(),
                    format!(
                        "Provide {} — e.g. {}",
                        required,
                        example_for(required, param.param_type, param.maximum)
                    ),
                ),
                None => (String::new(), format!("Provide {required}")),
            };
            return Err(ValidationFailure {
                parameter: required.clone(),
                expected,
                actual: "missing".to_string(),
                message: format!(
                    "Missing required parameter '{required}' for tool '{}'",
                    def.name
                ),
                suggestion,
            });
        }
    }
    for param in &def.parameters.properties {
        let Some(value) = object.get(&param.name) else {
            continue;
        };
        if !type_matches(param.param_type, value) {
            return Err(ValidationFailure {
                parameter: param.name.clone(),
                expected: param.param_type.as_str().to_string(),
                actual: json_type_name(value).to_string(),
                message: format!(
                    "Parameter '{}' must be {}, got {}",
                    param.name,
                    param.param_type.as_str(),
                    json_type_name(value)
                ),
                suggestion: format!(
                    "Use {}",
                    example_for(&param.name, param.param_type, param.maximum)
                ),
            });
        }
        if let Some(allowed) = &param.enum_values {
            let actual = value.as_str().unwrap_or_default();
            if !allowed.iter().any(|candidate| candidate == actual) {
                return Err(ValidationFailure {
                    parameter: param.name.clone(),
                    expected: format!("one of: {}", allowed.join(", ")),
                    actual: actual.to_string(),
                    message: format!(
                        "Parameter '{}' must be one of {}, got \"{actual}\"",
                        param.name,
                        allowed.join(", ")
                    ),
                    suggestion: format!(
                        "Use {}: \"{}\"",
                        param.name,
                        allowed.first().map_or("example", String::as_str)
                    ),
                });
            }
        }
        let int_value = if param.param_type == ParamType::Integer {
            value
                .as_i64()
                .or_else(|| value.as_u64().and_then(|n| i64::try_from(n).ok()))
        } else {
            None
        };
        if let Some(int_value) = int_value {
            let below = param.minimum.is_some_and(|min| int_value < min);
            let above = param.maximum.is_some_and(|max| int_value > max);
            if below || above {
                let bounds = match (param.minimum, param.maximum) {
                    (Some(min), Some(max)) => format!("between {min} and {max}"),
                    (Some(min), None) => format!("at least {min}"),
                    (None, Some(max)) => format!("at most {max}"),
                    (None, None) => String::new(),
                };
                return Err(ValidationFailure {
                    parameter: param.name.clone(),
                    expected: format!("integer {bounds}"),
                    actual: int_value.to_string(),
                    message: format!(
                        "Parameter '{}' must be {bounds}, got {int_value}",
                        param.name
                    ),
                    suggestion: format!(
                        "Use {}",
                        example_for(&param.name, ParamType::Integer, param.maximum)
                    ),
                });
            }
        }
    }
    Ok(())
}

/// 2–3 line abbreviated schema embedded in validation error results so
/// the model stops repeating the same mistake.
pub fn schema_reminder(def: &ToolDefinition) -> String {
    let mut parts: Vec<String> = Vec::new();
    for param in &def.parameters.properties {
        let required = def.parameters.required.contains(&param.name);
        let mut piece = format!("{}{}", param.name, param.param_type.as_str());
        if let Some(allowed) = &param.enum_values {
            piece.push_str(&format!(" (one of: {})", allowed.join("|")));
        }
        if let (Some(min), Some(max)) = (param.minimum, param.maximum) {
            piece.push_str(&format!(" {min}..{max}"));
        }
        if required {
            piece = format!("*{piece}*");
        }
        parts.push(piece);
    }
    format!(
        "Schema reminder: {}({}) — *name* = required",
        def.name,
        parts.join(", ")
    )
}
