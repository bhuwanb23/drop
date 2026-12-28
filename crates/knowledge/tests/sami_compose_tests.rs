//! Sub-phase 1.10 compose/ordering guide tests: 3 (ADD COLUMN),
//! 4 (DROP COLUMN), 5 (ADD CONSTRAINT FK), 7 (topological sort),
//! 8 (cycle detection), 14 (multi-schema).
#![allow(clippy::unwrap_used, clippy::panic)]

use knowledge::sami::{
    parse_sql_text, topo_order, DbDialect, Framework, MigrationFileRecord, MutableSchema,
};
use std::path::PathBuf;

fn apply_sql(schema: &mut MutableSchema, sql: &str) {
    let parsed = parse_sql_text(sql, DbDialect::PostgreSql);
    assert_eq!(parsed.parse_errors, 0, "fixture SQL must parse: {sql}");
    for stmt in &parsed.statements {
        schema.apply(stmt);
    }
}

fn users_table(schema: &MutableSchema) -> &knowledge::sami::MutableTable {
    schema
        .table(&("public".to_string(), "users".to_string()))
        .unwrap()
}

/// Guides 3+4+5: ADD COLUMN lands at position 3 nullable; DROP
/// COLUMN removes it; ADD CONSTRAINT FK wires cascade + refs.
#[test]
fn compose_sequence_add_drop_and_fk() {
    let mut schema = MutableSchema::new();
    apply_sql(
        &mut schema,
        "CREATE TABLE users (id SERIAL PRIMARY KEY, name TEXT NOT NULL)",
    );
    apply_sql(
        &mut schema,
        "ALTER TABLE users ADD COLUMN email VARCHAR(255)",
    );
    let users = users_table(&schema);
    assert_eq!(users.columns.len(), 3, "guide 3: three columns");
    let email = &users.columns[2];
    assert_eq!(email.name, "email");
    assert_eq!(email.data_type, "VARCHAR(255)");
    assert!(email.nullable, "no NOT NULL specified");
    assert_eq!(users.columns[0].name, "id");
    assert!(users.columns[0].is_primary_key);
    assert!(!users.columns[0].nullable);
    assert!(!users.columns[1].nullable, "name was NOT NULL");

    apply_sql(&mut schema, "ALTER TABLE users DROP COLUMN email");
    let users = users_table(&schema);
    assert_eq!(users.columns.len(), 2, "guide 4: email gone");
    assert_eq!(users.columns[1].name, "name");

    apply_sql(
        &mut schema,
        "CREATE TABLE orders (id INTEGER PRIMARY KEY, user_id INTEGER NOT NULL)",
    );
    apply_sql(
        &mut schema,
        "ALTER TABLE orders ADD CONSTRAINT fk_orders_users \
         FOREIGN KEY (user_id) REFERENCES users(id) ON DELETE CASCADE",
    );
    let orders = schema
        .table(&("public".to_string(), "orders".to_string()))
        .unwrap();
    let fk = orders
        .constraints
        .iter()
        .find(|c| c.kind.as_str() == "FK")
        .expect("guide 5: FK constraint row present");
    assert_eq!(fk.name.as_deref(), Some("fk_orders_users"));
    assert_eq!(fk.cascade_delete.as_deref(), Some("CASCADE"));
    assert_eq!(
        fk.ref_table,
        Some(("public".to_string(), "users".to_string())),
        "ref_table_id source matches users table"
    );
    assert_eq!(fk.ref_columns, Some(vec!["id".to_string()]));
    assert_eq!(fk.columns, vec!["user_id".to_string()]);
}

fn rec(version: &str, order: i64, preds: &[&str]) -> MigrationFileRecord {
    MigrationFileRecord {
        file_path: PathBuf::from(format!("migrations/{version}.py")),
        relative_path: format!("migrations/{version}.py"),
        framework: Framework::Django,
        version_string: version.to_string(),
        version_order: order,
        is_up: true,
        is_down: false,
        checksum: String::new(),
        predecessors: preds.iter().map(|s| s.to_string()).collect(),
        modified_secs: 0,
    }
}

/// Guide 7: diamond dependencies order 1 < {2,3} < 4.
#[test]
fn topo_sort_respects_diamond_dependencies() {
    let records = vec![
        rec("0001_initial", 1, &[]),
        rec("0002_add_orders", 2, &["0001_initial"]),
        rec("0003_add_products", 3, &["0001_initial"]),
        rec(
            "0004_add_items",
            4,
            &["0002_add_orders", "0003_add_products"],
        ),
    ];
    let outcome = topo_order(&records);
    assert_eq!(outcome.order.len(), 4);
    assert_eq!(outcome.order[0], 0, "0001 first");
    assert_eq!(outcome.order[3], 3, "0004 last");
    let mut middle: Vec<usize> = outcome.order[1..3].to_vec();
    middle.sort_unstable();
    assert_eq!(middle, vec![1, 2], "2 and 3 in the middle");
    assert!(outcome.cycle.is_empty() && outcome.orphans.is_empty());
}

/// Guide 8: A↔B cycle → both excluded and reported; independent C
/// still ordered (no crash).
#[test]
fn topo_sort_excludes_cycle_but_keeps_acyclic_rest() {
    let records = vec![rec("a", 1, &["b"]), rec("b", 2, &["a"]), rec("c", 3, &[])];
    let outcome = topo_order(&records);
    assert_eq!(outcome.order, vec![2], "only C composes");
    let mut cycle = outcome.cycle.clone();
    cycle.sort_unstable();
    assert_eq!(cycle, vec![0, 1]);
}

/// Guide 14: multi-schema tables stay isolated; cross-schema FK
/// links to the right (schema, table).
#[test]
fn multi_schema_tables_and_cross_schema_fk() {
    let mut schema = MutableSchema::new();
    apply_sql(
        &mut schema,
        "CREATE TABLE public.users (id INTEGER PRIMARY KEY)",
    );
    apply_sql(
        &mut schema,
        "CREATE TABLE analytics.events (id INTEGER PRIMARY KEY, user_id INTEGER REFERENCES public.users(id))",
    );
    assert_eq!(schema.tables.len(), 2);
    assert!(schema
        .table(&("analytics".to_string(), "events".to_string()))
        .is_some());
    let events = schema
        .table(&("analytics".to_string(), "events".to_string()))
        .unwrap();
    let fk = events
        .constraints
        .iter()
        .find(|c| c.kind.as_str() == "FK")
        .expect("inline FK present");
    assert_eq!(
        fk.ref_table,
        Some(("public".to_string(), "users".to_string()))
    );
}
