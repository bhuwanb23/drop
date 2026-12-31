//! Shared `Tracer`: the single write path for `action_trace` rows.

use std::io::{Read, Write};
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};

use chrono::Utc;
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use flate2::Compression;
use rusqlite::{params, Connection};

use crate::types::{ActionType, AgentError, Phase, SessionId, SessionStatus, TraceId};

use super::event::TraceEvent;
use super::format::format_log;
use super::log::LogEntry;
use super::row::{self, RowData};
use super::state::{PopupKind, StateUpdate};

pub const PAYLOAD_COMPRESS_THRESHOLD: usize = 1024;

#[derive(Clone)]
pub struct Tracer {
    inner: Arc<TracerInner>,
}

/// CI-mode sink invoked with every state update (sub-phase 3.9).
pub type StateSink = Arc<dyn Fn(&StateUpdate) + Send + Sync>;

struct TracerInner {
    conn: Mutex<Connection>,
    session_id: SessionId,
    log_tx: Option<Sender<LogEntry>>,
    state_tx: Option<Sender<StateUpdate>>,
    turn: Arc<AtomicU32>,
    sequence: AtomicU64,
    phase: Mutex<Phase>,
    /// Per-phase turn maxima for `Turns` state updates
    /// (sub-phase 3.9); set once at session start.
    phase_maxes: Mutex<[u32; 4]>,
    /// Optional CI-mode sink receiving every state update
    /// (sub-phase 3.9): formats updates as stdout lines.
    state_sink: Mutex<Option<StateSink>>,
}

impl Tracer {
    pub fn new(
        conn: Connection,
        session_id: SessionId,
        log_tx: Option<Sender<LogEntry>>,
        state_tx: Option<Sender<StateUpdate>>,
        turn: Arc<AtomicU32>,
    ) -> Self {
        Self {
            inner: Arc::new(TracerInner {
                conn: Mutex::new(conn),
                session_id,
                log_tx,
                state_tx,
                turn,
                sequence: AtomicU64::new(0),
                phase: Mutex::new(Phase::Orient),
                phase_maxes: Mutex::new([0; 4]),
                state_sink: Mutex::new(None),
            }),
        }
    }

    /// Build a Tracer over a fresh in-memory database. A placeholder session
    /// row is inserted so foreign keys are satisfied.
    pub fn in_memory(
        session_id: SessionId,
        log_tx: Option<Sender<LogEntry>>,
        state_tx: Option<Sender<StateUpdate>>,
    ) -> Result<Self, AgentError> {
        let conn = crate::db::open_in_memory().map_err(|e| AgentError::Database {
            message: e.to_string(),
            query: None,
        })?;
        conn.execute(
            "INSERT INTO sessions (
                session_id, task_description, status, phase, project_root, created_at, updated_at
             ) VALUES (?1, 'test session', 'RUNNING', 'ORIENT', '.', 0, 0)",
            params![session_id.to_string()],
        )
        .map_err(db_err)?;
        Ok(Self::new(
            conn,
            session_id,
            log_tx,
            state_tx,
            Arc::new(AtomicU32::new(1)),
        ))
    }

    pub fn session_id(&self) -> SessionId {
        self.inner.session_id
    }

    pub fn current_sequence(&self) -> u64 {
        self.inner.sequence.load(Ordering::SeqCst)
    }

    pub fn with_connection<R>(&self, f: impl FnOnce(&Connection) -> R) -> R {
        let conn = self
            .inner
            .conn
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        f(&conn)
    }

    /// Set per-phase turn maxima (ORIENT/PLAN/EXECUTE/VERIFY)
    /// used in `Turns` state updates. Call once at session start.
    pub fn set_phase_maxes(&self, maxes: [u32; 4]) {
        let mut guard = self
            .inner
            .phase_maxes
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *guard = maxes;
    }

    fn phase_maxes_snapshot(&self) -> [u32; 4] {
        *self
            .inner
            .phase_maxes
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Install the CI-mode sink: invoked with every state update
    /// (channel-sent and `send_state` alike) for stdout lines.
    pub fn set_state_sink(&self, sink: StateSink) {
        let mut guard = self
            .inner
            .state_sink
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *guard = Some(sink);
    }

    /// Set the current turn stamped on subsequently recorded rows
    /// (4.2): the run loop calls this each iteration alongside the
    /// tool-context turn so TOOL_RESULT/SIM rows carry the global
    /// turn instead of the construction-time placeholder.
    pub fn set_turn(&self, turn: u32) {
        self.inner.turn.store(turn, Ordering::SeqCst);
    }

    /// Send a structured state update directly (producers that
    /// know more than the trace row). Goes to the TUI channel
    /// and the CI sink; send errors are ignored (TUI may have
    /// exited — the agent continues regardless).
    pub fn send_state(&self, update: StateUpdate) {
        if let Some(tx) = &self.inner.state_tx {
            let _ = tx.send(update.clone());
        }
        let guard = self
            .inner
            .state_sink
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(sink) = guard.as_ref() {
            sink(&update);
        }
    }

    /// Record one event. Writes the trace row and sends the TUI log entry and
    /// state update synchronously before returning.
    pub fn record(&self, event: TraceEvent) -> Result<TraceId, AgentError> {
        log::trace!("Recording trace event: {}", event.event_name());
        let formatted = format_log(&event);
        let trace_id = TraceId::new();
        let now = Utc::now();
        let now_ts = now.timestamp();
        let turn = self.inner.turn.load(Ordering::SeqCst);
        let current_phase = *lock(&self.inner.phase)?;
        let (phase, row_turn) = row::phase_and_turn(&event, current_phase, turn);
        let mut row = row::build_row(&event, current_phase, turn);
        row.notes = Some(formatted.message.clone());
        let sequence = self.inner.sequence.fetch_add(1, Ordering::SeqCst) + 1;
        let large_payload = row.large_payload.take();
        let session_id = self.inner.session_id.to_string();

        {
            let conn = lock(&self.inner.conn)?;
            if row.action_type == ActionType::ToolResult
                && row.evidence_hash.is_some()
                && row.tool_name.is_some()
            {
                let start = row_turn.saturating_sub(3);
                let seen: i64 = conn
                    .query_row(
                        "SELECT COUNT(*) FROM action_trace
                         WHERE session_id = ?1 AND action_type = 'TOOL_RESULT'
                           AND tool_name = ?2 AND evidence_hash = ?3
                           AND turn_number >= ?4 AND turn_number <= ?5",
                        params![
                            session_id,
                            row.tool_name.as_deref(),
                            row.evidence_hash.as_deref(),
                            start,
                            row_turn
                        ],
                        |r| r.get(0),
                    )
                    .map_err(db_err)?;
                if seen > 0 {
                    row.backward_signals = row.backward_signals.saturating_add(1);
                }
            }

            insert_trace_row(
                &conn,
                &trace_id,
                &session_id,
                row_turn,
                sequence,
                phase,
                &row,
                now_ts,
            )?;
            if let Some(bytes) = large_payload {
                insert_payload(&conn, &trace_id, &bytes, now_ts)?;
            }
            if let TraceEvent::SessionEnded {
                final_status,
                total_tokens,
                total_turns,
                ..
            } = &event
            {
                let completed_at = if matches!(
                    final_status,
                    SessionStatus::Completed | SessionStatus::Failed | SessionStatus::Halted
                ) {
                    Some(now_ts)
                } else {
                    None
                };
                conn.execute(
                    "UPDATE sessions SET status = ?1, phase = ?2, tokens_used = ?3,
                        total_turns = ?4, updated_at = ?5, completed_at = ?6
                     WHERE session_id = ?7",
                    params![
                        final_status.to_string(),
                        phase.to_string(),
                        *total_tokens,
                        *total_turns,
                        now_ts,
                        completed_at,
                        session_id,
                    ],
                )
                .map_err(db_err)?;
            }
        }

        if let TraceEvent::PhaseTransition { to_phase, .. } = &event {
            *lock(&self.inner.phase)? = *to_phase;
        }

        let entry = LogEntry {
            timestamp: now,
            tag: formatted.tag,
            message: formatted.message,
            full_content: formatted.full_content,
            trace_id,
            severity: formatted.severity,
            verbose_only: formatted.verbose_only,
        };
        if let Some(tx) = &self.inner.log_tx {
            let _ = tx.send(entry);
        }

        if let Some(update) = state_update_for(&event, &self.phase_maxes_snapshot()) {
            self.send_state(update);
        }

        Ok(trace_id)
    }

    /// Trace writes commit immediately; this method exists for the shutdown
    /// path and future batching so callers do not change.
    pub fn flush(&self) -> Result<(), AgentError> {
        log::debug!("Tracer flush requested (writes are already committed)");
        Ok(())
    }

    /// Load the full uncompressed payload for a trace entry, if one was stored.
    pub fn load_payload(&self, trace_id: TraceId) -> Result<Option<Vec<u8>>, AgentError> {
        let conn = lock(&self.inner.conn)?;
        let row: Option<(Vec<u8>, i64)> = conn
            .query_row(
                "SELECT payload, compressed FROM trace_payloads WHERE trace_id = ?1",
                params![trace_id.to_string()],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .map(Some)
            .or_else(|e| match e {
                rusqlite::Error::QueryReturnedNoRows => Ok(None),
                other => Err(db_err(other)),
            })?;
        let Some((bytes, compressed)) = row else {
            return Ok(None);
        };
        if compressed == 0 {
            return Ok(Some(bytes));
        }
        let mut decoder = GzDecoder::new(bytes.as_slice());
        let mut out = Vec::new();
        decoder
            .read_to_end(&mut out)
            .map_err(|e| AgentError::Database {
                message: format!("payload decompression failed: {e}"),
                query: None,
            })?;
        Ok(Some(out))
    }
}

// Flat parameters mirror the action_trace columns one-to-one.
#[allow(clippy::too_many_arguments)]
fn insert_trace_row(
    conn: &Connection,
    trace_id: &TraceId,
    session_id: &str,
    turn_number: u32,
    sequence_number: u64,
    phase: Phase,
    row: &RowData,
    created_at: i64,
) -> Result<(), AgentError> {
    conn.execute(
        "INSERT INTO action_trace (
            trace_id, session_id, turn_number, sequence_number, phase, action_type,
            tool_name, tool_call_id, tool_input, tool_output, payload, evidence_hash,
            esce_layer, sim_check, sim_verdict, pevg_score, forward_signals,
            backward_signals, tokens_this_turn, duration_ms, created_at, notes
         ) VALUES (
            ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15,
            ?16, ?17, ?18, ?19, ?20, ?21, ?22
         )",
        params![
            trace_id.to_string(),
            session_id,
            turn_number,
            sequence_number as i64,
            phase.to_string(),
            row.action_type.to_string(),
            row.tool_name,
            row.tool_call_id,
            row.tool_input,
            row.tool_output,
            row.payload,
            row.evidence_hash,
            row.esce_layer.map(|l| l.to_string()),
            row.sim_check,
            row.sim_verdict,
            row.pevg_score,
            row.forward_signals,
            row.backward_signals,
            row.tokens_this_turn,
            row.duration_ms.map(|v| v as i64),
            created_at,
            row.notes,
        ],
    )
    .map(|_| ())
    .map_err(db_err)
}

fn insert_payload(
    conn: &Connection,
    trace_id: &TraceId,
    bytes: &[u8],
    created_at: i64,
) -> Result<(), AgentError> {
    let (stored, compressed) = if bytes.len() > PAYLOAD_COMPRESS_THRESHOLD {
        let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(bytes).map_err(|e| AgentError::Database {
            message: format!("payload compression failed: {e}"),
            query: None,
        })?;
        let out = encoder.finish().map_err(|e| AgentError::Database {
            message: format!("payload compression failed: {e}"),
            query: None,
        })?;
        (out, 1_i64)
    } else {
        (bytes.to_vec(), 0_i64)
    };
    conn.execute(
        "INSERT INTO trace_payloads (trace_id, payload, size_bytes, compressed, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![
            trace_id.to_string(),
            stored,
            bytes.len() as i64,
            compressed,
            created_at
        ],
    )
    .map(|_| ())
    .map_err(db_err)
}

fn phase_index(phase: Phase) -> usize {
    match phase {
        Phase::Orient => 0,
        Phase::Plan => 1,
        Phase::Execute => 2,
        Phase::Verify => 3,
    }
}

fn state_update_for(event: &TraceEvent, phase_maxes: &[u32; 4]) -> Option<StateUpdate> {
    match event {
        TraceEvent::PhaseTransition { to_phase, .. } => Some(StateUpdate::PhaseChanged(*to_phase)),
        TraceEvent::TurnStarted {
            phase,
            turn_number,
            phase_turn,
        } => Some(StateUpdate::Turns {
            current: u32::from(*phase_turn),
            max: phase_maxes[phase_index(*phase)],
            total: *turn_number,
        }),
        TraceEvent::ModelCallStarted {
            model_name, phase, ..
        } => Some(StateUpdate::ModelCallStarted {
            model_name: model_name.clone(),
            phase: *phase,
        }),
        TraceEvent::ModelCallCompleted {
            prompt_tokens,
            completion_tokens,
            stream_duration_ms,
            ..
        } => Some(StateUpdate::ModelCallCompleted {
            prompt_tokens: *prompt_tokens,
            completion_tokens: *completion_tokens,
            duration_ms: *stream_duration_ms,
        }),
        TraceEvent::SessionEnded {
            final_status,
            nodes_completed,
            nodes_total,
            ..
        } => Some(StateUpdate::SessionComplete {
            status: *final_status,
            nodes_completed: *nodes_completed,
            nodes_total: *nodes_total,
        }),
        TraceEvent::ImpossibilityDeclared { declaration, .. } => Some(StateUpdate::PopupRequest {
            kind: PopupKind::ImpossibilityDeclared {
                summary: declaration.specific_constraint.clone(),
            },
        }),
        TraceEvent::BudgetStateChanged {
            new_state,
            tokens_at_transition,
            budget_total,
            ..
        } => Some(StateUpdate::BudgetUpdated {
            used: *tokens_at_transition,
            total: *budget_total,
            state: *new_state,
        }),
        TraceEvent::SimCheckRan { pevg_score, .. } => Some(StateUpdate::PevgUpdated(*pevg_score)),
        TraceEvent::SimRunCompleted {
            layer_results,
            overall,
            total_duration_ms,
            budget_exceeded,
            context_modifications_count,
            ..
        } if *budget_exceeded || *context_modifications_count > 0 || overall != "Proceed" => {
            Some(StateUpdate::SimRun {
                passed: layer_results.iter().filter(|l| l.verdict == "PASS").count() as u32,
                overall: overall.clone(),
                total_ms: *total_duration_ms,
                budget_exceeded: *budget_exceeded,
            })
        }
        TraceEvent::ToolCalled { tool_name, .. } => {
            Some(StateUpdate::ToolStarted(tool_name.clone()))
        }
        TraceEvent::ToolResultReceived {
            success, cache_hit, ..
        } => Some(StateUpdate::ToolEnded {
            success: *success,
            cache_hit: *cache_hit,
        }),
        TraceEvent::ExecuteTurnStarted {
            node_qualified_name,
            completed_nodes_count,
            nodes_total,
            ..
        } => Some(StateUpdate::Entity {
            name: node_qualified_name.clone(),
            done: *completed_nodes_count,
            total: *nodes_total,
        }),
        TraceEvent::NodeCompletionDetected {
            node_qualified_name,
            completed_nodes_count,
            nodes_total,
            ..
        } => Some(StateUpdate::Entity {
            name: node_qualified_name.clone(),
            done: *completed_nodes_count,
            total: *nodes_total,
        }),
        _ => None,
    }
}

fn lock<T>(mutex: &Mutex<T>) -> Result<std::sync::MutexGuard<'_, T>, AgentError> {
    mutex.lock().map_err(|_| AgentError::Internal {
        message: "tracer lock poisoned".into(),
        context: None,
    })
}

fn db_err(error: rusqlite::Error) -> AgentError {
    AgentError::Database {
        message: error.to_string(),
        query: None,
    }
}
