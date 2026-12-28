#![allow(clippy::unwrap_used, clippy::panic, clippy::expect_used)]
//! Guide tests 1–5, 10–13 for structured output (sub-phase 2.5):
//! schema derivation, post-hoc validation categories, auto-corrections,
//! few-shot inclusion logic, and schema-version compatibility.
//! Tests 6–9 and 14–16 live in structured_call_tests.rs.

mod common;

use agent_core::types::{
    check_plan_compatibility, validated_plan_schema, PlanCompat, CURRENT_PLAN_SCHEMA_VERSION,
};
use common::test_config;
use serde_json::{json, Value};
use session::structured_output::prompt::{
    plan_system_prompt, should_include_few_shot, FewShotPolicy, NoFewShotPolicy,
    ThresholdFewShotPolicy, FEW_SHOT_EXAMPLE,
};
use session::structured_output::schema::{compressed_schema, full_schema};
use session::structured_output::validate::{
    validate_plan, NoopQualifiedNameChecker, VALID_CHANGE_TYPES,
};

fn valid_plan() -> Value {
    serde_json::from_str(FEW_SHOT_EXAMPLE).expect("few-shot example parses")
}

fn definitions(schema: &Value) -> &Value {
    schema
        .get("definitions")
        .or_else(|| schema.get("$defs"))
        .expect("schema carries definitions")
}

fn resolve<'a>(schema: &'a Value, mut node: &'a Value) -> &'a Value {
    while let Some(reference) = node.get("$ref").and_then(Value::as_str) {
        let key = reference.rsplit('/').next().expect("ref key");
        node = &definitions(schema)[key];
    }
    node
}

#[test]
fn g01_schema_derivation_correctness() {
    let schema = validated_plan_schema();
    let meta = schema["$schema"].as_str().expect("$schema present");
    assert!(
        meta.contains("draft-07"),
        "expected draft-07 schema, got {meta}"
    );
    // The derived schema must itself compile as a validator.
    assert!(jsonschema::validator_for(&schema).is_ok());

    let required: Vec<&str> = schema["required"]
        .as_array()
        .expect("required array")
        .iter()
        .filter_map(Value::as_str)
        .collect();
    for field in [
        "nodes",
        "edges",
        "parallel_groups",
        "topological_order",
        "complexity",
        "token_budget",
        "multi_agent_viable",
        "estimated_turns",
    ] {
        assert!(required.contains(&field), "missing required field {field}");
    }

    // Enum sets match the Rust variants exactly (set equality).
    let enums: Vec<Vec<String>> = definitions(&schema)
        .as_object()
        .expect("definitions object")
        .values()
        .filter_map(|def| def.get("enum"))
        .filter_map(|e| {
            e.as_array().map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect::<Vec<_>>()
            })
        })
        .collect();
    let mut expected_change: Vec<String> =
        VALID_CHANGE_TYPES.iter().map(|s| s.to_string()).collect();
    expected_change.sort();
    assert!(
        enums.iter().any(|e| {
            let mut sorted = e.clone();
            sorted.sort();
            sorted == expected_change
        }),
        "change_type enum not found in {enums:?}"
    );
    assert!(enums.iter().any(|e| {
        let mut sorted = e.clone();
        sorted.sort();
        sorted == ["Complex", "Moderate", "Simple"]
    }));

    // Node schema: integer ids, nested object resolved via $ref.
    let node_def = &definitions(&schema)["ValidatedTDGNode"];
    let node_id_type = resolve(&schema, &node_def["properties"]["node_id"])["type"]
        .as_str()
        .expect("node_id type");
    assert_eq!(node_id_type, "integer");
    let change_type = resolve(&schema, &node_def["properties"]["change_type"]);
    let change_values: Vec<&str> = change_type["enum"]
        .as_array()
        .expect("change_type enum")
        .iter()
        .filter_map(Value::as_str)
        .collect();
    assert_eq!(change_values.len(), VALID_CHANGE_TYPES.len());
    for variant in VALID_CHANGE_TYPES {
        assert!(
            change_values.contains(&variant),
            "missing variant {variant}"
        );
    }
    let node_required: Vec<&str> = node_def["required"]
        .as_array()
        .expect("node required")
        .iter()
        .filter_map(Value::as_str)
        .collect();
    assert!(node_required.contains(&"qualified_name"));
    assert!(node_required.contains(&"change_description"));

    // Compressed form (sent to Ollama) strips metadata but keeps refs.
    let compressed = compressed_schema().to_string();
    assert!(!compressed.contains("\"title\""));
    assert!(compressed.contains("\"definitions\"") || compressed.contains("\"$defs\""));
    assert!(full_schema().to_string().contains("\"nodes\""));
}

#[test]
fn g02_valid_output_passes_all_checks() {
    let (report, _) = validate_plan(&valid_plan(), &NoopQualifiedNameChecker);
    assert!(report.passed, "report: {report:?}");
    assert!(report.schema_errors.is_empty());
    assert!(report.referential_errors.is_empty());
    assert!(report.semantic_errors.is_empty());
    assert!(report.auto_corrections_applied.is_empty());
}

#[test]
fn g03_invalid_enum_value_caught() {
    let mut plan = valid_plan();
    plan["nodes"][0]["change_type"] = json!("BugFix");
    let (report, _) = validate_plan(&plan, &NoopQualifiedNameChecker);
    assert!(!report.passed);
    let err = report
        .schema_errors
        .iter()
        .find(|e| e.path.contains("change_type"))
        .expect("change_type schema error");
    assert_eq!(err.actual.as_deref(), Some("\"BugFix\""));
    let required = err.required.as_deref().expect("required hint present");
    assert!(
        required.contains("Fix"),
        "required should list options: {required}"
    );
}

#[test]
fn g04_referential_integrity_failure_caught() {
    let mut plan = valid_plan();
    plan["edges"][0]["from_node"] = json!(5);
    let (report, _) = validate_plan(&plan, &NoopQualifiedNameChecker);
    assert!(!report.passed);
    assert!(
        report.schema_errors.is_empty(),
        "schema conformance must pass (integer is in-shape): {:?}",
        report.schema_errors
    );
    assert!(
        report
            .referential_errors
            .iter()
            .any(|e| e.contains("from_node 5")),
        "got {:?}",
        report.referential_errors
    );
}

#[test]
fn g05_topological_order_violation_caught() {
    let mut plan = valid_plan();
    plan["topological_order"] = json!([1, 0]);
    let (report, _) = validate_plan(&plan, &NoopQualifiedNameChecker);
    assert!(!report.passed);
    assert!(
        report
            .referential_errors
            .iter()
            .any(|e| e.contains("DependsOn violation")),
        "got {:?}",
        report.referential_errors
    );
}

#[test]
fn g10_budget_complexity_auto_correction() {
    let mut plan = valid_plan();
    plan["token_budget"] = json!(35_000);
    let (report, corrected) = validate_plan(&plan, &NoopQualifiedNameChecker);
    assert!(report.passed, "auto-corrected plans pass: {report:?}");
    assert_eq!(corrected["token_budget"], json!(15_000));
    assert_eq!(report.auto_corrections_applied.len(), 1);
    let fix = &report.auto_corrections_applied[0];
    assert_eq!(fix.field, "token_budget");
    assert_eq!(fix.from, "35000");
    assert_eq!(fix.to, "15000");
}

#[test]
fn g11_multi_agent_viable_auto_correction() {
    let mut plan = valid_plan();
    plan["multi_agent_viable"] = json!(true);
    plan["parallel_groups"] = json!([[0, 1]]);
    let (report, corrected) = validate_plan(&plan, &NoopQualifiedNameChecker);
    assert_eq!(corrected["multi_agent_viable"], json!(false));
    assert!(
        report
            .auto_corrections_applied
            .iter()
            .any(|fix| fix.field == "multi_agent_viable"),
        "got {:?}",
        report.auto_corrections_applied
    );
}

#[test]
fn g12_few_shot_inclusion_logic() {
    assert!(should_include_few_shot(2));
    assert!(!should_include_few_shot(0));
    assert!(ThresholdFewShotPolicy {
        prior_correction_attempts: 2
    }
    .include_example());
    assert!(!NoFewShotPolicy.include_example());
    let with_example = plan_system_prompt(true);
    assert!(with_example.contains("Example of a valid response"));
    assert!(with_example.contains("auth::token::validate"));
    let without = plan_system_prompt(false);
    assert!(!without.contains("Example of a valid response"));
}

#[test]
fn g13_schema_version_compatibility() {
    assert_eq!(
        check_plan_compatibility(CURRENT_PLAN_SCHEMA_VERSION),
        PlanCompat::Current
    );
    assert_eq!(
        check_plan_compatibility(CURRENT_PLAN_SCHEMA_VERSION + 1),
        PlanCompat::Incompatible {
            stored: CURRENT_PLAN_SCHEMA_VERSION + 1,
            current: CURRENT_PLAN_SCHEMA_VERSION,
        }
    );
    assert_eq!(
        check_plan_compatibility(0),
        PlanCompat::Incompatible {
            stored: 0,
            current: CURRENT_PLAN_SCHEMA_VERSION,
        }
    );

    // DB round-trip: v17 column defaults to current for legacy rows and
    // stores an incompatible version distinctly.
    let dir = std::env::temp_dir().join(format!("agent-structured-g13-{}", uuid::Uuid::new_v4()));
    let db_path = dir.join("agent.db");
    let conn = agent_core::db::open(&db_path).unwrap();
    let config = test_config();
    let session = agent_core::trace::create_session(&conn, "g13 task", &dir, &config).unwrap();
    let insert = "INSERT INTO task_plans (plan_id, session_id, complexity, token_budget, \
                  nodes, edges, parallel_groups, critical_path, multi_agent_viable, \
                  estimated_turns, created_at) VALUES (?1, ?2, 'Simple', 15000, '[]', '[]', \
                  '[]', '[]', 0, 4, 0)";
    conn.execute(
        insert,
        rusqlite::params!["plan-default-row", session.session_id.to_string()],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO task_plans (plan_id, session_id, complexity, token_budget, nodes, edges, \
         parallel_groups, critical_path, multi_agent_viable, estimated_turns, schema_version, \
         created_at) VALUES (?1, ?2, 'Simple', 15000, '[]', '[]', '[]', '[]', 0, 4, 2, 0)",
        rusqlite::params!["plan-future-row", session.session_id.to_string()],
    )
    .unwrap();
    let read_version = |plan_id: &str| -> u32 {
        conn.query_row(
            "SELECT schema_version FROM task_plans WHERE plan_id = ?1",
            rusqlite::params![plan_id],
            |row| row.get::<_, i64>(0),
        )
        .unwrap() as u32
    };
    assert_eq!(
        read_version("plan-default-row"),
        CURRENT_PLAN_SCHEMA_VERSION
    );
    assert_eq!(
        check_plan_compatibility(read_version("plan-default-row")),
        PlanCompat::Current
    );
    assert_eq!(
        check_plan_compatibility(read_version("plan-future-row")),
        PlanCompat::Incompatible {
            stored: 2,
            current: CURRENT_PLAN_SCHEMA_VERSION,
        }
    );
    drop(conn);
    let _ = std::fs::remove_dir_all(&dir);
}
