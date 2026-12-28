#![allow(clippy::unwrap_used, clippy::panic, clippy::expect_used)]
//! Guide tests 13-14 for the PHA phase state machine (sub-phase 3.1):
//! sessions-row updates per turn and the orphan-session sweep.

mod common;

use std::path::PathBuf;

use agent_core::db;
use agent_core::trace::{create_session_with_tiers, SessionTiers};
use agent_core::types::{Phase, SessionId};
use common::*;
use session::pha::state::{PhaseStateMachine, TransitionReason};
use session::pha::transitions::{execute_transition, halt_orphan_sessions, persist_turn_counters};

fn temp_root(tag: &str) -> PathBuf {
    std::env::temp_dir().join(format!("drop-pha-{tag}-{}", std::process::id()))
}

fn machine(session_id: SessionId) -> PhaseStateMachine {
    let config = test_config();
    PhaseStateMachine::new(
        session_id,
        "add a hello_world function".to_string(),
        &config.phases,
        &test_assignment(),
        test_tracer(),
    )
}

/// T13 — sessions row: tiers recorded at creation, counters per turn.
#[test]
fn t13_sessions_row_updates() {
    let root = temp_root("t13");
    std::fs::create_dir_all(&root).unwrap();
    let (conn, _path) = db::open_project(&root).unwrap();
    let assignment = test_assignment();
    let tiers = SessionTiers {
        tier1_model: assignment.tier1_model.clone(),
        tier2_model: assignment.tier2_model.clone(),
        tier3_model: assignment.tier3_model.clone(),
    };
    let config = test_config();
    let session =
        create_session_with_tiers(&conn, "add hello_world", &root, &config, Some(&tiers)).unwrap();
    // Hard-gate regression: tiers must not be "unset".
    let (t1, t2, t3, phase): (String, String, String, String) = conn
        .query_row(
            "SELECT tier1_model, tier2_model, tier3_model, phase FROM sessions \
             WHERE session_id = ?1",
            rusqlite::params![session.session_id.to_string()],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .unwrap();
    assert_eq!(t1, assignment.tier1_model);
    assert_eq!(t2, assignment.tier2_model);
    assert_eq!(t3, assignment.tier3_model);
    assert_eq!(phase, "ORIENT");

    let mut state = machine(session.session_id);
    state.turn_counters.increment(Phase::Orient);
    persist_turn_counters(&conn, &session.session_id, 1, 1234).unwrap();
    execute_transition(
        &mut state,
        Phase::Plan,
        TransitionReason::NaturalCompletion,
        &conn,
    )
    .unwrap();
    let (turns, tokens, phase): (i64, i64, String) = conn
        .query_row(
            "SELECT total_turns, tokens_used, phase FROM sessions WHERE session_id = ?1",
            rusqlite::params![session.session_id.to_string()],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .unwrap();
    assert_eq!(turns, 1);
    assert_eq!(tokens, 1234);
    assert_eq!(phase, "PLAN");
    let _ = std::fs::remove_dir_all(&root);
}

/// T14 — orphan RUNNING sessions are halted at session start.
#[test]
fn t14_orphan_session_detection() {
    let root = temp_root("t14");
    std::fs::create_dir_all(&root).unwrap();
    let (conn, _path) = db::open_project(&root).unwrap();
    let config = test_config();
    let orphan = create_session_with_tiers(&conn, "orphan task", &root, &config, None).unwrap();
    let fresh = create_session_with_tiers(&conn, "fresh task", &root, &config, None).unwrap();
    let stale = chrono::Utc::now().timestamp() - 120;
    conn.execute(
        "UPDATE sessions SET updated_at = ?1 WHERE session_id = ?2",
        rusqlite::params![stale, orphan.session_id.to_string()],
    )
    .unwrap();

    let halted = halt_orphan_sessions(&conn).unwrap();
    assert_eq!(halted.len(), 1);
    assert_eq!(halted[0], orphan.session_id.to_string());
    let status_of = |id: &SessionId| -> String {
        conn.query_row(
            "SELECT status FROM sessions WHERE session_id = ?1",
            rusqlite::params![id.to_string()],
            |row| row.get(0),
        )
        .unwrap()
    };
    assert_eq!(status_of(&orphan.session_id), "HALTED");
    assert_eq!(status_of(&fresh.session_id), "RUNNING");
    let _ = std::fs::remove_dir_all(&root);
}
