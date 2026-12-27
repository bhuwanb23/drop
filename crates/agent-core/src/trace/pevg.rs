//! PEVG (Progress Evidence Value Gate) computation from the action trace.
//!
//! Formula (spec `docs/spec/pevg.md`):
//! `score = F / max(1, (B * 2) + (C * T * 0.5) + 1)`
//! where `C = tokens_used / token_budget`, `T` is trailing turns with no
//! forward signal, `F` is forward signals and `B` is backward signals in the
//! lookback window. The result is clamped to `0.0..=1.0`.

use crate::types::{AgentError, SessionId};

pub const DEFAULT_PEVG_WINDOW_TURNS: u32 = 10;
pub const HEALTHY_THRESHOLD: f32 = 0.7;
pub const DEGRADED_THRESHOLD: f32 = 0.4;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PevgResult {
    pub score: f32,
    pub forward_signals: u32,
    pub backward_signals: u32,
    pub tokens_used: u32,
    pub token_budget: u32,
    pub trailing_no_forward_turns: u32,
}

/// Pure formula over already-computed inputs.
pub fn pevg_formula(
    forward_signals: u32,
    backward_signals: u32,
    tokens_used: u32,
    token_budget: u32,
    trailing_no_forward_turns: u32,
) -> f32 {
    let f = forward_signals as f32;
    let b = backward_signals as f32;
    let c = if token_budget == 0 {
        1.0
    } else {
        tokens_used as f32 / token_budget as f32
    };
    let t = trailing_no_forward_turns as f32;
    let denominator = (b * 2.0 + c * t * 0.5 + 1.0).max(1.0);
    (f / denominator).clamp(0.0, 1.0)
}

/// Compute PEVG from the trace over the last `window_turns` turns.
pub fn compute_pevg(
    conn: &rusqlite::Connection,
    session_id: SessionId,
    token_budget: u32,
    window_turns: u32,
) -> Result<PevgResult, AgentError> {
    let sid = session_id.to_string();
    let window = window_turns.max(1);
    let max_turn: Option<u32> = conn
        .query_row(
            "SELECT MAX(turn_number) FROM action_trace WHERE session_id = ?1",
            [&sid],
            |row| row.get(0),
        )
        .map_err(db_err)?;
    let Some(max_turn) = max_turn else {
        return Ok(PevgResult {
            score: 0.0,
            forward_signals: 0,
            backward_signals: 0,
            tokens_used: 0,
            token_budget,
            trailing_no_forward_turns: 0,
        });
    };
    let start_turn = max_turn.saturating_sub(window - 1);

    let (forward_signals, backward_signals): (i64, i64) = conn
        .query_row(
            "SELECT COALESCE(SUM(forward_signals), 0), COALESCE(SUM(backward_signals), 0)
             FROM action_trace
             WHERE session_id = ?1 AND turn_number >= ?2 AND turn_number <= ?3",
            rusqlite::params![sid, start_turn, max_turn],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .map_err(db_err)?;

    let tokens_used: i64 = conn
        .query_row(
            "SELECT COALESCE(SUM(tokens_this_turn), 0) FROM action_trace WHERE session_id = ?1",
            [&sid],
            |row| row.get(0),
        )
        .map_err(db_err)?;

    // Sum forward signals per turn in the window to find the trailing streak.
    let mut stmt = conn
        .prepare(
            "SELECT turn_number, COALESCE(SUM(forward_signals), 0)
             FROM action_trace
             WHERE session_id = ?1 AND turn_number >= ?2 AND turn_number <= ?3
             GROUP BY turn_number
             ORDER BY turn_number DESC",
        )
        .map_err(db_err)?;
    let rows = stmt
        .query_map(rusqlite::params![sid, start_turn, max_turn], |row| {
            Ok((row.get::<_, u32>(0)?, row.get::<_, i64>(1)?))
        })
        .map_err(db_err)?;
    let mut trailing = 0u32;
    for row in rows {
        let (_, fwd) = row.map_err(db_err)?;
        if fwd > 0 {
            break;
        }
        trailing += 1;
    }

    let forward_signals = forward_signals.max(0) as u32;
    let backward_signals = backward_signals.max(0) as u32;
    let tokens_used = tokens_used.max(0) as u32;
    let score = pevg_formula(
        forward_signals,
        backward_signals,
        tokens_used,
        token_budget,
        trailing,
    );

    Ok(PevgResult {
        score,
        forward_signals,
        backward_signals,
        tokens_used,
        token_budget,
        trailing_no_forward_turns: trailing,
    })
}

/// Band label used by the TUI and SIM.
pub fn pevg_band(score: f32) -> &'static str {
    if score >= HEALTHY_THRESHOLD {
        "healthy"
    } else if score >= DEGRADED_THRESHOLD {
        "degraded"
    } else {
        "critical"
    }
}

fn db_err(error: rusqlite::Error) -> AgentError {
    AgentError::Database {
        message: error.to_string(),
        query: None,
    }
}
