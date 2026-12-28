//! Correction protocol helpers (sub-phase 2.5): targeted correction
//! prompt construction and regression detection. The loop itself lives
//! in `call.rs`.

use super::validate::{PartialPlan, ValidationReport};

/// True when a correction made things worse (more blocking errors than
/// the previous attempt) — the model is regressing, so stop spending
/// attempts and escalate to the extraction fallback.
pub fn is_regression(previous_errors: u32, new_errors: u32) -> bool {
    new_errors > previous_errors
}

/// Flat, prompt-ready error lines: schema errors first (with JSON
/// path, provided value, and required shape), then referential and
/// semantic failures.
pub fn error_strings(report: &ValidationReport) -> Vec<String> {
    let mut lines: Vec<String> = report
        .schema_errors
        .iter()
        .map(|err| {
            format!(
                "{}: {} (provided: {}, required: {})",
                err.path,
                err.message,
                err.actual.as_deref().unwrap_or("?"),
                err.required.as_deref().unwrap_or("per schema")
            )
        })
        .collect();
    lines.extend(report.referential_errors.iter().cloned());
    lines.extend(report.semantic_errors.iter().cloned());
    lines
}

/// Build the targeted correction prompt: only the failing fields are
/// named, with provided/required examples, plus the preservation
/// instruction. When partial recovery ran, valid nodes are called out
/// for exact preservation and only broken fields are listed for repair.
pub fn build_correction_prompt(report: &ValidationReport, partial: Option<&PartialPlan>) -> String {
    let mut prompt = String::from("Your previous response had the following JSON schema errors:\n");

    let mut numbered: Vec<String> = Vec::new();
    for err in report.schema_errors.iter().take(3) {
        numbered.push(format!(
            "{}: {}\n  Example of what was provided: {}\n  What is required: {}",
            err.path,
            err.message,
            err.actual.as_deref().unwrap_or("?"),
            err.required.as_deref().unwrap_or("per schema")
        ));
    }
    for err in report.referential_errors.iter().take(3) {
        numbered.push(err.clone());
    }
    for err in report.semantic_errors.iter().take(3) {
        numbered.push(err.clone());
    }
    if numbered.is_empty() {
        numbered.push("the response was not valid JSON".to_string());
    }

    for (index, item) in numbered.iter().enumerate() {
        prompt.push_str(&format!("\nError {}: {}\n", index + 1, item));
    }

    if let Some(partial) = partial {
        if !partial.valid_node_ids.is_empty() {
            prompt.push_str(&format!(
                "\nThese nodes were valid and must be preserved exactly: {:?}\n",
                partial.valid_node_ids
            ));
        }
        if !partial.invalid_fields.is_empty() {
            prompt.push_str(&format!(
                "Fix only these fields: {}\n",
                partial.invalid_fields.join(", ")
            ));
        }
    }

    prompt.push_str(
        "\nPlease provide a corrected JSON object that:\n\
         1. Fixes only the errors listed above\n\
         2. Preserves all other fields exactly as they were\n\
         3. Produces valid JSON matching the schema\n\
         \nCorrected JSON:",
    );
    prompt
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::structured_output::validate::SchemaError;

    fn sample_report() -> ValidationReport {
        ValidationReport {
            passed: false,
            schema_errors: vec![SchemaError {
                path: "/nodes/0/change_type".to_string(),
                message: "\"BugFix\" is not one of [\"Fix\"]".to_string(),
                actual: Some("\"BugFix\"".to_string()),
                required: Some("one of [Fix, Feature, ...]".to_string()),
            }],
            referential_errors: vec![],
            semantic_errors: vec![],
            semantic_warnings: vec![],
            auto_corrections_applied: vec![],
        }
    }

    #[test]
    fn correction_prompt_is_targeted_with_preservation() {
        let prompt = build_correction_prompt(&sample_report(), None);
        assert!(prompt.contains("/nodes/0/change_type"));
        assert!(prompt.contains("\"BugFix\""));
        assert!(prompt.contains("Preserves all other fields exactly as they were"));
        assert!(prompt.contains("Corrected JSON:"));
    }

    #[test]
    fn regression_detection() {
        assert!(is_regression(3, 5));
        assert!(!is_regression(5, 3));
        assert!(!is_regression(3, 3));
    }
}
