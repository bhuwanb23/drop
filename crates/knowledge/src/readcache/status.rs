//! ReadCache status snapshot (sub-phase 1.9): latest-session
//! counts for `agent index status`, read from the v9 `read_cache`
//! table. The live watcher counters live on
//! [`super::WatchHandle`]; one-shot CLI commands host no watcher.

use super::ReadCacheError;
use rusqlite::OptionalExtension;

/// Aggregate ReadCache state for the most recently active session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadCacheStatus {
    /// Session with the newest `last_read_at`; `None` when the
    /// table is empty.
    pub session_id: Option<String>,
    pub files_cached: i64,
    pub stale_entries: i64,
    /// Sum of `stat_size` for that session, in bytes.
    pub memory_bytes: i64,
    /// Configured content budget these numbers sit within.
    pub max_memory_mb: u32,
}

/// Snapshot the latest session's cache state. An empty table yields
/// zeroed counts with `session_id: None`.
pub fn status_snapshot(
    conn: &rusqlite::Connection,
    max_memory_mb: u32,
) -> Result<ReadCacheStatus, ReadCacheError> {
    let session_id: Option<String> = conn
        .query_row(
            "SELECT session_id FROM read_cache ORDER BY last_read_at DESC LIMIT 1",
            [],
            |r| r.get(0),
        )
        .optional()?;
    let Some(session_id) = session_id else {
        return Ok(ReadCacheStatus {
            session_id: None,
            files_cached: 0,
            stale_entries: 0,
            memory_bytes: 0,
            max_memory_mb,
        });
    };
    let (files_cached, stale_entries, memory_bytes): (i64, i64, i64) = conn.query_row(
        "SELECT COUNT(*), COALESCE(SUM(is_stale), 0), COALESCE(SUM(stat_size), 0)
         FROM read_cache WHERE session_id = ?1",
        rusqlite::params![session_id],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    Ok(ReadCacheStatus {
        session_id: Some(session_id),
        files_cached,
        stale_entries,
        memory_bytes,
        max_memory_mb,
    })
}
