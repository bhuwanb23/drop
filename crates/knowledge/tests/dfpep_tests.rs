//! Guide tests 1-7 for sub-phase 1.11 (DFPEP): caller traversal,
//! intent gating, type users, implementors, depth limits, hubs,
//! cycles. Fixture graph rows are inserted directly.
#![allow(clippy::unwrap_used, clippy::panic)]

use agent_core::db;
use knowledge::dfpep::{
    dfpep_walk, ChangeIntent, ChangeReason, DFPEPConfig, DFPEPEntity, DFPEPResult, DependencyTier,
};
use rusqlite::Connection;
use std::sync::atomic::{AtomicUsize, Ordering};

static EDGE_SEQ: AtomicUsize = AtomicUsize::new(0);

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

fn absent(res: &DFPEPResult, id: &str) -> bool {
    res.dependency_set.iter().all(|e| e.entity_id != id)
}

/// Guide test 1 — basic caller traversal: direct callers are
/// Tier A must-edit; primary first; callers share a parallel group.
#[test]
fn test1_basic_caller_traversal() {
    let fx = fixture();
    add_entity(&fx.conn, "v", "auth::validate", "Function", 1, false);
    add_entity(&fx.conn, "a", "api::authenticate", "Function", 1, false);
    add_entity(&fx.conn, "l", "api::login", "Function", 1, false);
    add_edge(
        &fx.conn,
        "a",
        "api::authenticate",
        Some("v"),
        "auth::validate",
        "Calls",
        1.0,
    );
    add_edge(
        &fx.conn,
        "l",
        "api::login",
        Some("v"),
        "auth::validate",
        "Calls",
        1.0,
    );

    let res = walk(&fx, &["v"], ChangeIntent::SignatureChange);
    assert_eq!(find(&res, "v").change_reason, ChangeReason::PrimaryTarget);
    for caller in ["a", "l"] {
        let e = find(&res, caller);
        assert_eq!(
            e.dependency_tier,
            DependencyTier::A,
            "{caller} must be Tier A"
        );
        assert!(e.must_edit, "{caller} must_edit at confidence 1.0");
        assert_eq!(e.depth_from_primary, 1);
        assert!(
            find(&res, "v").topological_position < e.topological_position,
            "primary edits before its callers"
        );
    }
    assert_eq!(
        find(&res, "a").parallel_group_id,
        find(&res, "l").parallel_group_id,
        "independent callers share a parallel group"
    );
}

/// Guide test 2 — BehaviorChange skips callers, keeps tests.
#[test]
fn test2_behavior_change_skips_callers() {
    let fx = fixture();
    add_entity(&fx.conn, "v", "auth::validate", "Function", 1, false);
    add_entity(&fx.conn, "a", "api::authenticate", "Function", 1, false);
    add_entity(&fx.conn, "t", "tests::test_validate", "Function", 1, true);
    add_edge(
        &fx.conn,
        "a",
        "api::authenticate",
        Some("v"),
        "auth::validate",
        "Calls",
        1.0,
    );
    add_edge(
        &fx.conn,
        "t",
        "tests::test_validate",
        Some("v"),
        "auth::validate",
        "Calls",
        1.0,
    );

    let res = walk(&fx, &["v"], ChangeIntent::BehaviorChange);
    assert!(
        absent(&res, "a"),
        "callers not traversed for BehaviorChange"
    );
    let test = find(&res, "t");
    assert_eq!(test.dependency_tier, DependencyTier::B);
    assert_eq!(test.change_reason, ChangeReason::TestUpdate);
    assert_eq!(res.dependency_set.len(), 2, "only primary + covering test");
}

/// Guide test 3 — TypeChange finds direct type users as Tier B.
#[test]
fn test3_type_change_traversal() {
    let fx = fixture();
    add_entity(&fx.conn, "tok", "auth::Token", "Struct", 1, false);
    add_entity(&fx.conn, "v", "auth::validate", "Function", 1, false);
    add_entity(&fx.conn, "cs", "auth::create_session", "Function", 1, false);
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
        "cs",
        "auth::create_session",
        Some("tok"),
        "auth::Token",
        "References",
        1.0,
    );

    let res = walk(&fx, &["tok"], ChangeIntent::TypeChange);
    for user in ["v", "cs"] {
        let e = find(&res, user);
        assert_eq!(e.dependency_tier, DependencyTier::B, "{user} is Tier B");
        assert_eq!(e.change_reason, ChangeReason::TypeUserUpdate);
        assert!(!e.must_edit, "Tier B never auto-must-edit");
    }
}

/// Guide test 4 — Implements traversal: implementors are Tier A.
#[test]
fn test4_implements_traversal() {
    let fx = fixture();
    add_entity(&fx.conn, "auth", "auth::Authenticator", "Trait", 1, false);
    add_entity(&fx.conn, "ta", "auth::TokenAuth", "Struct", 1, false);
    add_entity(&fx.conn, "sa", "auth::SessionAuth", "Struct", 1, false);
    add_edge(
        &fx.conn,
        "ta",
        "auth::TokenAuth",
        Some("auth"),
        "auth::Authenticator",
        "Implements",
        1.0,
    );
    add_edge(
        &fx.conn,
        "sa",
        "auth::SessionAuth",
        Some("auth"),
        "auth::Authenticator",
        "Implements",
        1.0,
    );

    let res = walk(&fx, &["auth"], ChangeIntent::SignatureChange);
    for impl_id in ["ta", "sa"] {
        let e = find(&res, impl_id);
        assert_eq!(e.dependency_tier, DependencyTier::A);
        assert_eq!(e.change_reason, ChangeReason::ImplementorUpdate);
        assert!(e.must_edit);
    }
}

/// Guide test 5 — depth limits: across-community budget is 2 hops
/// past the first crossing; deeper entities are not found.
#[test]
fn test5_depth_limit_enforcement() {
    let fx = fixture();
    // Chain E->D->C->B->A (each calls the previous); new community
    // at every hop away from the primary.
    for (id, comm) in [("A", 1), ("B", 2), ("C", 3), ("D", 4), ("E", 5)] {
        add_entity(&fx.conn, id, &format!("m::{id}"), "Function", comm, false);
    }
    add_edge(&fx.conn, "B", "m::B", Some("A"), "m::A", "Calls", 1.0);
    add_edge(&fx.conn, "C", "m::C", Some("B"), "m::B", "Calls", 1.0);
    add_edge(&fx.conn, "D", "m::D", Some("C"), "m::C", "Calls", 1.0);
    add_edge(&fx.conn, "E", "m::E", Some("D"), "m::D", "Calls", 1.0);

    let res = walk(&fx, &["A"], ChangeIntent::SignatureChange);
    assert_eq!(find(&res, "B").depth_from_primary, 1);
    assert_eq!(find(&res, "C").depth_from_primary, 2);
    assert!(absent(&res, "D"), "cross-community depth budget exhausted");
    assert!(absent(&res, "E"));
    assert!(res.has_cross_community_deps);
}

/// Guide test 6 — hub primary: direct callers found, expansion
/// capped at depth 1, warning recorded.
#[test]
fn test6_hub_entity_detection() {
    let fx = fixture();
    add_entity(&fx.conn, "log", "core::log", "Function", 1, false);
    // Outgoing fans to 15 distinct communities -> hub by the
    // outgoing-edges rule (>10 threshold).
    for i in 0..15 {
        let h = format!("h{i}");
        add_entity(
            &fx.conn,
            &h,
            &format!("m::helper{i}"),
            "Function",
            10 + i,
            false,
        );
        add_edge(
            &fx.conn,
            "log",
            "core::log",
            Some(&h),
            &format!("m::helper{i}"),
            "Calls",
            1.0,
        );
    }
    // Three direct callers, each with its own caller.
    for i in 0..3 {
        let c = format!("c{i}");
        let cc = format!("cc{i}");
        add_entity(&fx.conn, &c, &format!("m::caller{i}"), "Function", 1, false);
        add_entity(&fx.conn, &cc, &format!("m::top{i}"), "Function", 1, false);
        add_edge(
            &fx.conn,
            &c,
            &format!("m::caller{i}"),
            Some("log"),
            "core::log",
            "Calls",
            1.0,
        );
        add_edge(
            &fx.conn,
            &cc,
            &format!("m::top{i}"),
            Some(&c),
            &format!("m::caller{i}"),
            "Calls",
            1.0,
        );
    }

    let res = walk(&fx, &["log"], ChangeIntent::SignatureChange);
    for i in 0..3 {
        find(&res, &format!("c{i}"));
        assert!(
            absent(&res, &format!("cc{i}")),
            "hub primary caps expansion at depth 1"
        );
    }
    assert!(
        res.dfpep_warnings
            .iter()
            .any(|w| w.contains("Hub entity detected: core::log")),
        "hub warning recorded: {:?}",
        res.dfpep_warnings
    );
}

/// Guide test 7 — mutual recursion: cycle grouped + warned, BFS
/// terminates, members sit at consecutive positions.
#[test]
fn test7_cycle_detection() {
    let fx = fixture();
    add_entity(&fx.conn, "A", "m::a", "Function", 1, false);
    add_entity(&fx.conn, "B", "m::b", "Function", 1, false);
    add_edge(&fx.conn, "A", "m::a", Some("B"), "m::b", "Calls", 1.0);
    add_edge(&fx.conn, "B", "m::b", Some("A"), "m::a", "Calls", 1.0);

    let res = walk(&fx, &["A"], ChangeIntent::SignatureChange);
    let a = find(&res, "A");
    let b = find(&res, "B");
    assert_eq!(res.cyclic_groups.len(), 1);
    assert_eq!(res.cyclic_groups[0].len(), 2);
    assert!(res
        .dfpep_warnings
        .iter()
        .any(|w| w.contains("Circular dependency")));
    let diff = (i64::from(a.topological_position) - i64::from(b.topological_position)).abs();
    assert_eq!(diff, 1, "cycle members grouped at consecutive positions");
}
