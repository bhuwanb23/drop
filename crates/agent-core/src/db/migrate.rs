//! Schema migrations that run before the current schema is re-applied.

use rusqlite::Connection;

use super::{DbError, SCHEMA_VERSION};

/// Bring an older database up to `SCHEMA_VERSION`.
pub fn migrate(conn: &Connection, from: i64) -> Result<(), DbError> {
    if from == SCHEMA_VERSION {
        return Ok(());
    }
    if from == 1 {
        migrate_v1_to_v2(conn)?;
        return Ok(());
    }
    Err(DbError::OlderSchema {
        found: from,
        expected: SCHEMA_VERSION,
    })
}

/// Version 2 rebuilds `action_trace` with the extra columns and action types.
/// SQLite cannot alter a CHECK constraint, so the table is copied and swapped.
fn migrate_v1_to_v2(conn: &Connection) -> Result<(), DbError> {
    conn.execute_batch("PRAGMA foreign_keys = OFF;")?;
    let result = (|| -> Result<(), DbError> {
        let tx = conn.unchecked_transaction()?;
        tx.execute_batch(
            "ALTER TABLE action_trace RENAME TO action_trace_v1;
             CREATE TABLE action_trace (
                trace_id          TEXT PRIMARY KEY,
                session_id        TEXT    NOT NULL REFERENCES sessions(session_id),
                turn_number       INTEGER NOT NULL,
                sequence_number   INTEGER NOT NULL DEFAULT 0,
                phase             TEXT    NOT NULL,
                action_type       TEXT    NOT NULL CHECK (action_type IN (
                                    'TOOL_CALL', 'TOOL_RESULT', 'MODEL_RESPONSE', 'SIM_CHECK',
                                    'EIL_FINDING', 'VIS_FINDING', 'BUDGET_EVENT', 'PHASE_TRANSITION',
                                    'COMPACTION', 'CHECKPOINT', 'IMPOSSIBILITY_DECLARATION',
                                    'USER_OVERRIDE', 'SESSION_START', 'SESSION_END')),
                tool_name         TEXT,
                tool_call_id      TEXT,
                tool_input        TEXT,
                tool_output       TEXT,
                payload           TEXT,
                evidence_hash     TEXT,
                esce_layer        TEXT    CHECK (esce_layer IN ('C', 'D', 'E', 'N')),
                sim_check         TEXT,
                sim_verdict       TEXT    CHECK (sim_verdict IN ('PASS', 'WARN', 'BLOCK', 'CHECKPOINT')),
                pevg_score        REAL,
                forward_signals   INTEGER,
                backward_signals  INTEGER,
                tokens_this_turn  INTEGER,
                duration_ms       INTEGER,
                created_at        INTEGER NOT NULL,
                notes             TEXT
             );
             INSERT INTO action_trace (
                trace_id, session_id, turn_number, sequence_number, phase, action_type,
                tool_name, tool_call_id, tool_input, tool_output, payload, evidence_hash,
                esce_layer, sim_check, sim_verdict, pevg_score, forward_signals,
                backward_signals, tokens_this_turn, duration_ms, created_at, notes
             )
             SELECT trace_id, session_id, turn_number, 0, phase, action_type,
                tool_name, NULL, tool_input, tool_output, NULL, evidence_hash,
                esce_layer, sim_check, sim_verdict, pevg_score, forward_signals,
                backward_signals, tokens_this_turn, duration_ms, created_at, notes
             FROM action_trace_v1;
             DROP TABLE action_trace_v1;
             UPDATE _schema_meta SET schema_version = 2 WHERE id = 1;",
        )?;
        tx.commit()?;
        Ok(())
    })();
    let _ = conn.execute_batch("PRAGMA foreign_keys = ON;");
    result
}
