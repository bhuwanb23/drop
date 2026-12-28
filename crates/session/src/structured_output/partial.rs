//! Partial recovery scan (sub-phase 2.5): identifies which nodes of a
//! schema-invalid plan are nevertheless fully valid, so the correction
//! prompt can preserve them and target only the broken fields.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::validate::{as_u32, VALID_CHANGE_TYPES};

/// Result of the partial recovery scan.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PartialPlan {
    pub valid_node_ids: Vec<u32>,
    /// Labels like `nodes[7].change_description`.
    pub invalid_fields: Vec<String>,
}

/// A node is valid when every field the schema requires is present
/// with the right shape (type + enum + range).
pub fn partial_recovery(value: &Value) -> PartialPlan {
    let mut plan = PartialPlan {
        valid_node_ids: Vec::new(),
        invalid_fields: Vec::new(),
    };
    let Some(nodes) = value.get("nodes").and_then(Value::as_array) else {
        plan.invalid_fields.push("nodes".to_string());
        return plan;
    };
    for (index, node) in nodes.iter().enumerate() {
        let mut invalid: Vec<String> = Vec::new();
        let mut flag = |field: &str| invalid.push(format!("nodes[{index}].{field}"));

        let node_id = as_u32(node.get("node_id"));
        if node_id.is_none() {
            flag("node_id");
        }
        for field in ["entity_name", "qualified_name", "file_path"] {
            let ok = node
                .get(field)
                .and_then(Value::as_str)
                .is_some_and(|s| !s.is_empty());
            if !ok {
                flag(field);
            }
        }
        let change_type_ok = node
            .get("change_type")
            .and_then(Value::as_str)
            .is_some_and(|ct| VALID_CHANGE_TYPES.contains(&ct));
        if !change_type_ok {
            flag("change_type");
        }
        let description_ok = node
            .get("change_description")
            .and_then(Value::as_str)
            .is_some_and(|d| d.chars().count() >= 10);
        if !description_ok {
            flag("change_description");
        }
        let tests_ok = node
            .get("covering_tests")
            .and_then(Value::as_array)
            .is_some_and(|arr| arr.iter().all(|v| v.is_string()));
        if !tests_ok {
            flag("covering_tests");
        }
        let score = node
            .get("estimated_complexity_score")
            .and_then(Value::as_u64);
        if !score.is_some_and(|n| (1..=5).contains(&n)) {
            flag("estimated_complexity_score");
        }
        if as_u32(node.get("community_id")).is_none() {
            flag("community_id");
        }
        for field in ["is_database_entity", "is_test_entity", "must_edit"] {
            if !node.get(field).is_some_and(Value::is_boolean) {
                flag(field);
            }
        }

        if invalid.is_empty() {
            if let Some(id) = node_id {
                plan.valid_node_ids.push(id);
            }
        } else {
            plan.invalid_fields.extend(invalid);
        }
    }
    plan
}
