//! Core Tracer and PEVG tests (guide tests 1-7).

use std::sync::mpsc;

use rusqlite::params;
use serde_json::json;
use uuid::Uuid;

use crate::trace::event::{SimVerdict, TraceEvent};
use crate::trace::log::{LogEntry, LogTag};
use crate::trace::pevg::{compute_pevg, pevg_formula};
use crate::trace::row::{canonical_json, sha256_hex};
use crate::trace::tracer::Tracer;
use crate::types::{Phase, SessionId};

fn tool_call(name: &str, phase: Phase, turn: u32) -> TraceEvent {
    TraceEvent::ToolCalled {
        call_id: Uuid::new_v4(),
        tool_name: name.into(),
        parameters: json!({"query": "auth", "scope": "signatures"}),
        phase,
        turn_number: turn,
    }
}

fn tool_result(output: serde_json::Value) -> TraceEvent {
    TraceEvent::ToolResultReceived {
        call_id: Uuid::new_v4(),
        tool_name: "read_file".into(),
        trl_stage_reached: 6,
        success: true,
        output,
        error: None,
        esce_layer: None,
        duration_ms: 12,
        cache_hit: false,
    }
}

#[test]
fn record_and_retrieve_tool_call() {
    let tracer = Tracer::in_memory(SessionId::new(), None, None).unwrap();
    let call_id = Uuid::new_v4();
    let params = json!({"query": "auth token", "scope": "signatures"});
    let event = TraceEvent::ToolCalled {
        call_id,
        tool_name: "search_code".into(),
        parameters: params.clone(),
        phase: Phase::Execute,
        turn_number: 2,
    };
    let trace_id = tracer.record(event).unwrap();
    let (action_type, tool_name, tool_input, tool_call_id): (String, String, String, String) =
        tracer.with_connection(|conn| {
            conn.query_row(
                "SELECT action_type, tool_name, tool_input, tool_call_id
                 FROM action_trace WHERE trace_id = ?1",
                params![trace_id.to_string()],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .unwrap()
        });
    assert!(trace_id.to_string().parse::<Uuid>().is_ok());
    assert_eq!(action_type, "TOOL_CALL");
    assert_eq!(tool_name, "search_code");
    assert_eq!(tool_input, canonical_json(&params));
    assert_eq!(tool_call_id, call_id.to_string());
}

#[test]
fn evidence_hash_is_stable_and_changes_with_output() {
    let tracer = Tracer::in_memory(SessionId::new(), None, None).unwrap();
    let output = json!({"content": "fn main() {}", "lines": 1});
    let first = tracer.record(tool_result(output.clone())).unwrap();
    let second = tracer.record(tool_result(output.clone())).unwrap();
    let changed = json!({"content": "fn main() {}", "lines": 2});
    let third = tracer.record(tool_result(changed)).unwrap();

    let hash_of = |id: crate::types::TraceId| {
        tracer.with_connection(|conn| {
            conn.query_row(
                "SELECT evidence_hash FROM action_trace WHERE trace_id = ?1",
                params![id.to_string()],
                |r| r.get::<_, String>(0),
            )
            .unwrap()
        })
    };
    let expected = sha256_hex(canonical_json(&output).as_bytes());
    assert_eq!(hash_of(first), expected);
    assert_eq!(hash_of(second), expected);
    assert_ne!(hash_of(third), expected);
}

#[test]
fn sequence_numbers_preserve_record_order() {
    let tracer = Tracer::in_memory(SessionId::new(), None, None).unwrap();
    let names = ["a", "b", "c", "d", "e"];
    for name in names {
        tracer.record(tool_call(name, Phase::Execute, 3)).unwrap();
    }
    let rows: Vec<(i64, String)> = tracer.with_connection(|conn| {
        let mut stmt = conn
            .prepare(
                "SELECT sequence_number, tool_name FROM action_trace
                 ORDER BY session_id, turn_number, sequence_number",
            )
            .unwrap();
        stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .map(|r| r.unwrap())
            .collect()
    });
    assert_eq!(rows.len(), 5);
    assert_eq!(
        rows.iter().map(|(_, n)| n.as_str()).collect::<Vec<_>>(),
        names
    );
    assert_eq!(
        rows.iter().map(|(s, _)| *s).collect::<Vec<_>>(),
        vec![1, 2, 3, 4, 5]
    );
}

#[test]
fn phase_transition_reaches_tui_channel() {
    let (tx, rx) = mpsc::channel();
    let tracer = Tracer::in_memory(SessionId::new(), Some(tx), None).unwrap();
    tracer
        .record(TraceEvent::PhaseTransition {
            from_phase: Phase::Orient,
            to_phase: Phase::Plan,
            turns_in_from_phase: 2,
            tokens_in_from_phase: 1200,
            reason: crate::trace::event::PhaseTransitionReason::NaturalCompletion,
            output_summary: "ORIENT complete".into(),
        })
        .unwrap();
    let entry: LogEntry = rx.recv().unwrap();
    assert_eq!(entry.tag, LogTag::Phase);
    assert!(!entry.verbose_only);
    assert!(entry.message.contains("ORIENT complete"));
    assert!(message_contains(&entry.message, "PLAN"));
    assert!(rx.try_recv().is_err());
}

fn message_contains(message: &str, needle: &str) -> bool {
    message.contains(needle)
}

#[test]
fn large_tool_output_is_offloaded_and_hashed_in_full() {
    let tracer = Tracer::in_memory(SessionId::new(), None, None).unwrap();
    let output = json!({"content": "x".repeat(20_000)});
    let full = canonical_json(&output);
    let trace_id = tracer.record(tool_result(output)).unwrap();

    let (stored, hash): (String, String) = tracer.with_connection(|conn| {
        conn.query_row(
            "SELECT tool_output, evidence_hash FROM action_trace WHERE trace_id = ?1",
            params![trace_id.to_string()],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap()
    });
    let marker: serde_json::Value = serde_json::from_str(&stored).unwrap();
    assert_eq!(marker["truncated"], true);
    assert_eq!(marker["size_bytes"], full.len());
    assert!(marker["preview"].as_str().unwrap().chars().count() <= 500);
    assert_eq!(hash, sha256_hex(full.as_bytes()));

    let payload_rows: i64 = tracer.with_connection(|conn| {
        conn.query_row(
            "SELECT COUNT(*) FROM trace_payloads WHERE trace_id = ?1",
            params![trace_id.to_string()],
            |r| r.get(0),
        )
        .unwrap()
    });
    assert_eq!(payload_rows, 1);
    let loaded = tracer.load_payload(trace_id).unwrap().unwrap();
    assert_eq!(String::from_utf8(loaded).unwrap(), full);
}

#[test]
fn sim_pass_log_is_verbose_only() {
    let (tx, rx) = mpsc::channel();
    let tracer = Tracer::in_memory(SessionId::new(), Some(tx), None).unwrap();
    tracer
        .record(TraceEvent::SimCheckRan {
            sim_layer: 2,
            check_name: "ATTRIBUTION_CHECK".into(),
            verdict: SimVerdict::Pass,
            evidence: None,
            action_taken: None,
            pevg_score: 0.8,
            forward_signals: 0,
            backward_signals: 0,
        })
        .unwrap();
    let entry = rx.recv().unwrap();
    assert_eq!(entry.tag, LogTag::Sim);
    assert!(entry.verbose_only);
    assert!(!entry.visible(false));
    assert!(entry.visible(true));
}

#[test]
fn pevg_matches_hand_calculation() {
    let session_id = SessionId::new();
    let tracer = Tracer::in_memory(session_id, None, None).unwrap();
    tracer.with_connection(|conn| {
        for turn in 1..=10u32 {
            let (fwd, back) = match turn {
                1 => (2, 0),
                2 => (2, 0),
                3 => (0, 2),
                6 => (0, 2),
                10 => (0, 1),
                _ => (0, 0),
            };
            conn.execute(
                "INSERT INTO action_trace (
                    trace_id, session_id, turn_number, sequence_number, phase, action_type,
                    forward_signals, backward_signals, tokens_this_turn, created_at
                 ) VALUES (?1, ?2, ?3, ?4, 'EXECUTE', 'MODEL_RESPONSE', ?5, ?6, 1000, 0)",
                params![
                    Uuid::new_v4().to_string(),
                    session_id.to_string(),
                    turn,
                    turn as i64,
                    fwd,
                    back
                ],
            )
            .unwrap();
        }
    });
    let result = tracer
        .with_connection(|conn| compute_pevg(conn, session_id, 20_000, 10))
        .unwrap();
    // F=4, B=5, C=10000/20000=0.5, T=8 trailing turns without forward signal.
    // score = 4 / max(1, 5*2 + 0.5*8*0.5 + 1) = 4 / 13
    let expected = 4.0 / 13.0;
    assert!(
        (result.score - expected).abs() < 1e-4,
        "score={}",
        result.score
    );
    assert_eq!(result.forward_signals, 4);
    assert_eq!(result.backward_signals, 5);
    assert_eq!(result.trailing_no_forward_turns, 8);
    assert_eq!(result.tokens_used, 10_000);
    assert!((pevg_formula(4, 5, 10_000, 20_000, 8) - expected).abs() < 1e-4);
}

/// Sub-phase 3.6 T16 (format half): NodeCompletionDetected renders
/// the checkmark log line for the TUI/trace log.
#[test]
fn t16_node_completion_format_line() {
    use crate::trace::format::format_log;
    use crate::types::NodeId;

    let event = TraceEvent::NodeCompletionDetected {
        node_id: NodeId(0),
        node_qualified_name: "crate::module0::alpha".to_string(),
        detection_criterion: vec!["ENTITY_EDITED".to_string(), "TESTS_PASS".to_string()],
        turn_number: 3,
        tests_passed: 1,
        completed_nodes_count: 1,
        nodes_total: 2,
    };
    let formatted = format_log(&event);
    assert!(
        formatted.message.contains("\u{2713} Node complete"),
        "checkmark line: {}",
        formatted.message
    );
    assert!(formatted.message.contains("crate::module0::alpha"));
    assert!(
        formatted.message.contains("1 tests passing"),
        "{}",
        formatted.message
    );
    assert!(
        !formatted.verbose_only,
        "node completions always show in the log"
    );
}
