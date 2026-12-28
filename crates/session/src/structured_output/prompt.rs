//! PLAN-phase structured-output prompting (sub-phase 2.5): the system
//! prompt addition that tells the model its response must be bare JSON
//! matching the schema, plus the conditional few-shot example.
//!
//! The few-shot decision needs the project's correction history
//! (ProjectMemory, Phase 7) — hence the [`FewShotPolicy`] seam: Phase 3
//! injects a policy backed by real history; the threshold default uses
//! a plain prior-attempt count.

/// System-prompt block appended to PLAN calls. Pinned (never compacted)
/// because it is essential structural guidance.
pub const STRUCTURED_OUTPUT_INSTRUCTIONS: &str = "\
Your response must be a valid JSON object matching the provided schema.

Do not include any text before or after the JSON object.
Do not wrap the JSON in markdown code blocks.
Do not add commentary or explanation after the JSON.

The JSON must contain:
- nodes: array of edit operations (required, min 1)
- edges: array of dependency relationships
- parallel_groups: array of groups of node indices
- topological_order: array of all node indices in execution order
- complexity: \"Simple\", \"Moderate\", or \"Complex\"
- token_budget: 15000 / 35000 / 75000 (matching complexity)
- multi_agent_viable: boolean

For each node, provide a specific change_description in one sentence.
Node IDs must be sequential integers starting from 0.";

/// Minimal valid example (2 nodes, 1 edge) shown to models that have
/// struggled with the schema in prior sessions.
pub const FEW_SHOT_EXAMPLE: &str = r#"{
  "nodes": [
    {
      "node_id": 0,
      "entity_name": "validate",
      "qualified_name": "auth::token::validate",
      "file_path": "src/auth/token.rs",
      "change_type": "Fix",
      "change_description": "Fix JWT expiry check to use UTC instead of local time",
      "covering_tests": ["auth::tests::test_validate_expiry"],
      "estimated_complexity_score": 2,
      "community_id": 2,
      "is_database_entity": false,
      "is_test_entity": false,
      "must_edit": true
    },
    {
      "node_id": 1,
      "entity_name": "authenticate",
      "qualified_name": "api::middleware::authenticate",
      "file_path": "src/api/middleware.rs",
      "change_type": "Fix",
      "change_description": "Update call site to handle new AuthError variant",
      "covering_tests": ["api::tests::test_authenticate"],
      "estimated_complexity_score": 1,
      "community_id": 3,
      "is_database_entity": false,
      "is_test_entity": false,
      "must_edit": true
    }
  ],
  "edges": [
    {
      "from_node": 1,
      "to_node": 0,
      "edge_type": "DependsOn",
      "reason": "authenticate calls validate and must be updated after validate's signature stabilizes"
    }
  ],
  "parallel_groups": [[0], [1]],
  "topological_order": [0, 1],
  "complexity": "Simple",
  "token_budget": 15000,
  "multi_agent_viable": false,
  "estimated_turns": 4
}"#;

/// Decides whether the few-shot example is worth its ~500 tokens:
/// projects whose prior PLAN phases needed correction attempts get it;
/// clean histories omit it.
pub fn should_include_few_shot(prior_correction_attempts: u32) -> bool {
    prior_correction_attempts > 0
}

/// Seam for the Phase 7 ProjectMemory-backed decision.
pub trait FewShotPolicy: Send + Sync {
    fn include_example(&self) -> bool;
}

/// Default policy driven by a plain count of prior correction attempts.
pub struct ThresholdFewShotPolicy {
    pub prior_correction_attempts: u32,
}

impl FewShotPolicy for ThresholdFewShotPolicy {
    fn include_example(&self) -> bool {
        should_include_few_shot(self.prior_correction_attempts)
    }
}

/// Policy that never includes the example (clean-history projects).
pub struct NoFewShotPolicy;

impl FewShotPolicy for NoFewShotPolicy {
    fn include_example(&self) -> bool {
        false
    }
}

/// Full structured-output system prompt for a PLAN call.
pub fn plan_system_prompt(include_example: bool) -> String {
    if include_example {
        format!(
            "{STRUCTURED_OUTPUT_INSTRUCTIONS}\n\nExample of a valid response:\n{FEW_SHOT_EXAMPLE}"
        )
    } else {
        STRUCTURED_OUTPUT_INSTRUCTIONS.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn few_shot_inclusion_threshold() {
        assert!(!should_include_few_shot(0));
        assert!(should_include_few_shot(1));
        assert!(should_include_few_shot(2));
        assert!(!NoFewShotPolicy.include_example());
        assert!(ThresholdFewShotPolicy {
            prior_correction_attempts: 2
        }
        .include_example());
    }

    #[test]
    fn system_prompt_variants() {
        let plain = plan_system_prompt(false);
        assert!(plain.contains("valid JSON object"));
        assert!(!plain.contains("Example of a valid response"));
        let with_example = plan_system_prompt(true);
        assert!(with_example.contains("Example of a valid response"));
        assert!(with_example.contains("auth::token::validate"));
        // The example itself must be parseable JSON.
        assert!(serde_json::from_str::<serde_json::Value>(FEW_SHOT_EXAMPLE).is_ok());
    }
}
