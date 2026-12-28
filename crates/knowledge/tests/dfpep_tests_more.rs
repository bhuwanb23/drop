//! Guide tests 8-12 for sub-phase 1.11 (DFPEP): topological
//! order, parallel groups, schema integration, and cache.
//! Split from dfpep_tests.rs for the <=400-line rule; tests
//! 13-15 live in dfpep_tests_extra.rs.
#![allow(clippy::unwrap_used, clippy::panic)]

use agent_core::db;
use knowledge::dfpep::{
    dfpep_walk, ChangeIntent, ChangeReason, DFPEPConfig, DFPEPEntity, DFPEPResult, DependencyTier,
    SchemaItemType,
};
use rusqlite::Connection;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

static EDGE_SEQ: AtomicUsize = AtomicUsize::new(1000);

struct Fixture {
    _path: std::path::PathBuf,
    conn: Connection,
}

fn fixture() -> Fixture {
    let n = EDGE_SEQ.fetch_add(1, Ordering::SeqCst);
    let path = std::env::temp_dir().join(format!("agent-dfpep-test-{}-{n}.db", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let conn = db::open(&path).unwrap();
    Fixture { _path: path, conn }
}

fn add_entity(
    conn: &Connection,
    id: &str,
    qname: &str,
    entity_type: &str,
    community: i64,
    is_test: bool,
) {
    let name = qname.rsplit("::").next().unwrap_or(qname);
    conn.execute(
        "INSERT INTO code_entities (entity_id, name, qualified_name, entity_type, \
         file_path, line_start, line_end, language, signature, community_id, is_test, \
         is_derived, indexed_at, git_commit) \
         VALUES (?1, ?2, ?3, ?4, ?5, 1, 9, 'rust', ?6, ?7, ?8, 0, 0, 'c1')",
        rusqlite::params![
            id,
            name,
            qname,
            entity_type,
            format!("src/{name}.rs"),
            format!("fn {name}()"),
            community,
            i64::from(is_test)
        ],
    )
    .unwrap();
}

fn add_edge(
    conn: &Connection,
    from_id: &str,
    from_q: &str,
    to_id: Option<&str>,
    to_q: &str,
    edge_type: &str,
    confidence: f64,
) {
    let n = EDGE_SEQ.fetch_add(1, Ordering::SeqCst);
    conn.execute(
        "INSERT INTO entity_edges VALUES (?1, ?2, ?3, ?4, ?5, ?6, 1.0, ?7, 'c1')",
        rusqlite::params![
            format!("edge-{n}"),
            from_id,
            to_id,
            from_q,
            to_q,
            edge_type,
            confidence
        ],
    )
    .unwrap();
}

fn walk(fx: &Fixture, ids: &[&str], intent: ChangeIntent) -> DFPEPResult {
    let owned: Vec<String> = ids.iter().map(|s| s.to_string()).collect();
    dfpep_walk(&fx.conn, &owned, &[intent], "c1", &DFPEPConfig::default()).unwrap()
}

fn find<'a>(res: &'a DFPEPResult, id: &str) -> &'a DFPEPEntity {
    res.dependency_set
        .iter()
        .find(|e| e.entity_id == id)
        .unwrap_or_else(|| panic!("entity {id} missing from DFPEP result"))
}

fn cache_rows(conn: &Connection) -> i64 {
    conn.query_row("SELECT COUNT(*) FROM dfpep_cache", [], |r| r.get(0))
        .unwrap()
}

/// Guide test 8 — topological order respects dependencies:
/// type T edits before validate, validate before authenticate.
#[test]
fn test8_topological_order() {
    let fx = fixture();
    add_entity(&fx.conn, "tok", "auth::Token", "Struct", 1, false);
    add_entity(&fx.conn, "v", "auth::validate", "Function", 1, false);
    add_entity(&fx.conn, "a", "api::authenticate", "Function", 1, false);
    add_edge(
        &fx.conn,
        "v",
        "auth::validate",
        Some("tok"),
        "auth::Token",
        "References",
        1.0,
    );
    add_edge(
        &fx.conn,
        "a",
        "api::authenticate",
        Some("tok"),
        "auth::Token",
        "References",
        1.0,
    );
    add_edge(
        &fx.conn,
        "a",
        "api::authenticate",
        Some("v"),
        "auth::validate",
        "Calls",
        1.0,
    );

    let res = walk(&fx, &["tok"], ChangeIntent::TypeChange);
    let (t, v, a) = (find(&res, "tok"), find(&res, "v"), find(&res, "a"));
    assert!(t.topological_position < v.topological_position);
    assert!(v.topological_position < a.topological_position);
    assert_ne!(t.parallel_group_id, v.parallel_group_id);
    assert_ne!(v.parallel_group_id, a.parallel_group_id);
    assert_eq!(
        res.parallel_groups.len(),
        3,
        "each level its own sequential group"
    );
}

/// Guide test 9 — parallel groups: independent callers of the
/// primary share a group that follows the primary's group.
#[test]
fn test9_parallel_groups() {
    let fx = fixture();
    add_entity(&fx.conn, "P", "m::p", "Function", 1, false);
    add_entity(&fx.conn, "A", "m::a", "Function", 1, false);
    add_entity(&fx.conn, "B", "m::b", "Function", 1, false);
    add_edge(&fx.conn, "A", "m::a", Some("P"), "m::p", "Calls", 1.0);
    add_edge(&fx.conn, "B", "m::b", Some("P"), "m::p", "Calls", 1.0);

    let res = walk(&fx, &["P"], ChangeIntent::SignatureChange);
    assert_eq!(
        find(&res, "A").parallel_group_id,
        find(&res, "B").parallel_group_id
    );
    assert_ne!(
        find(&res, "P").parallel_group_id,
        find(&res, "A").parallel_group_id
    );
    assert!(find(&res, "P").topological_position < find(&res, "A").topological_position);
}

/// Guide test 10 — schema integration: MigrationRequired item,
/// FK-referencing table affected, its ORM model Tier B.
#[test]
fn test10_schema_integration() {
    let fx = fixture();
    for (tid, name) in [("t_users", "users"), ("t_orders", "orders")] {
        fx.conn
            .execute(
                "INSERT INTO schema_tables (table_id, name, schema_name, \
                 row_count_estimate, has_data, indexed_at, git_commit) \
                 VALUES (?1, ?2, 'public', 0, 1, 0, 'c1')",
                rusqlite::params![tid, name],
            )
            .unwrap();
    }
    fx.conn
        .execute(
            "INSERT INTO schema_columns (column_id, table_id, name, data_type, \
             nullable, default_value, position, is_primary_key) VALUES \
             ('u1', 't_users', 'id', 'INTEGER', 0, NULL, 1, 1), \
             ('o1', 't_orders', 'user_id', 'INTEGER', 0, NULL, 1, 0)",
            [],
        )
        .unwrap();
    fx.conn
        .execute(
            "INSERT INTO schema_constraints (constraint_id, table_id, name, \
             constraint_type, column_ids, ref_table_id, ref_column_ids, \
             cascade_delete, cascade_update, is_deferrable) VALUES \
             ('fk1', 't_orders', 'fk_orders_user', 'FK', '[\"o1\"]', 't_users', \
              '[\"u1\"]', 'CASCADE', NULL, 0)",
            [],
        )
        .unwrap();
    add_entity(&fx.conn, "user", "myapp::User", "Class", 1, false);
    add_entity(&fx.conn, "ord", "myapp::Order", "Class", 1, false);
    add_edge(
        &fx.conn,
        "user",
        "myapp::User",
        None,
        "users",
        "Migrates",
        1.0,
    );
    add_edge(
        &fx.conn,
        "ord",
        "myapp::Order",
        None,
        "orders",
        "Migrates",
        1.0,
    );

    let res = walk(&fx, &["user"], ChangeIntent::SchemaChange);
    assert!(res.schema_items.iter().any(|i| {
        i.item_type == SchemaItemType::MigrationRequired && i.table_name.as_deref() == Some("users")
    }));
    assert!(res.schema_items.iter().any(|i| {
        i.item_type == SchemaItemType::TableAffected && i.table_name.as_deref() == Some("orders")
    }));
    let order_model = find(&res, "ord");
    assert_eq!(order_model.dependency_tier, DependencyTier::B);
    assert_eq!(order_model.change_reason, ChangeReason::SchemaOrmUpdate);
    assert_eq!(
        find(&res, "user").change_reason,
        ChangeReason::PrimaryTarget
    );
}

/// Guide test 11 — cache hit: second identical call is fast,
/// identical, and stores exactly one row.
#[test]
fn test11_cache_hit() {
    let fx = fixture();
    add_entity(&fx.conn, "v", "auth::validate", "Function", 1, false);
    add_entity(&fx.conn, "a", "api::authenticate", "Function", 1, false);
    add_edge(
        &fx.conn,
        "a",
        "api::authenticate",
        Some("v"),
        "auth::validate",
        "Calls",
        1.0,
    );

    let ids = vec!["v".to_string()];
    let first = dfpep_walk(
        &fx.conn,
        &ids,
        &[ChangeIntent::SignatureChange],
        "c1",
        &DFPEPConfig::default(),
    )
    .unwrap();
    let start = Instant::now();
    let second = dfpep_walk(
        &fx.conn,
        &ids,
        &[ChangeIntent::SignatureChange],
        "c1",
        &DFPEPConfig::default(),
    )
    .unwrap();
    assert!(
        start.elapsed() < Duration::from_millis(10),
        "cache hit must be under 10ms, took {:?}",
        start.elapsed()
    );
    assert_eq!(first, second);
    assert_eq!(cache_rows(&fx.conn), 1);
}

/// Guide test 12 — cache invalidation: a new git_commit misses
/// and recomputes (new cache row).
#[test]
fn test12_cache_invalidation() {
    let fx = fixture();
    add_entity(&fx.conn, "v", "auth::validate", "Function", 1, false);
    add_entity(&fx.conn, "a", "api::authenticate", "Function", 1, false);
    add_edge(
        &fx.conn,
        "a",
        "api::authenticate",
        Some("v"),
        "auth::validate",
        "Calls",
        1.0,
    );

    let ids = vec!["v".to_string()];
    dfpep_walk(
        &fx.conn,
        &ids,
        &[ChangeIntent::SignatureChange],
        "c1",
        &DFPEPConfig::default(),
    )
    .unwrap();
    assert_eq!(cache_rows(&fx.conn), 1);
    dfpep_walk(
        &fx.conn,
        &ids,
        &[ChangeIntent::SignatureChange],
        "c2",
        &DFPEPConfig::default(),
    )
    .unwrap();
    assert_eq!(
        cache_rows(&fx.conn),
        2,
        "commit change must miss and store a new row"
    );
}
