//! Incremental embedding updater (sub-phase 2.6): a pure debounce
//! buffer for changed-entity batches plus `apply_incremental`, which
//! deletes stale rows, re-embeds through the Phase 1.5 pass, and folds
//! the results into the in-memory cache. The ReadCache trigger that
//! feeds the buffer is wired by the Phase 3 harness; `poll_pending`
//! is the drain point it will call.

use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use knowledge::embed::{run_embedding_pass, status_snapshot, EmbedError, EmbeddingPassStats};

use super::EmbeddingClient;

/// Default debounce window (matches the Phase 1.9 watcher window).
pub const DEFAULT_DEBOUNCE_WINDOW: Duration = Duration::from_millis(500);

/// Accumulates changed entity ids until the debounce window closes,
/// then yields one merged, deduplicated batch.
#[derive(Debug, Clone)]
pub struct DebounceBuffer {
    window: Duration,
    pending: Vec<String>,
    first_seen: Option<Instant>,
}

impl Default for DebounceBuffer {
    fn default() -> Self {
        Self::with_window(DEFAULT_DEBOUNCE_WINDOW)
    }
}

impl DebounceBuffer {
    pub fn with_window(window: Duration) -> Self {
        Self {
            window,
            pending: Vec::new(),
            first_seen: None,
        }
    }

    /// Accumulate ids; the window starts at the first push after a drain.
    pub fn push(&mut self, ids: impl IntoIterator<Item = String>, now: Instant) {
        if self.pending.is_empty() {
            self.first_seen = Some(now);
        }
        self.pending.extend(ids);
    }

    /// Take the merged batch once the window has elapsed since the
    /// first pending push. Ids are deduplicated, order-preserved.
    pub fn drain_if_due(&mut self, now: Instant) -> Option<Vec<String>> {
        let first = self.first_seen?;
        if now.duration_since(first) < self.window {
            return None;
        }
        let mut seen = std::collections::HashSet::new();
        let batch: Vec<String> = self
            .pending
            .drain(..)
            .filter(|id| seen.insert(id.clone()))
            .collect();
        self.first_seen = None;
        Some(batch)
    }

    pub fn pending_count(&self) -> usize {
        self.pending.len()
    }
}

fn blob_to_f32s(blob: &[u8]) -> Vec<f32> {
    blob.chunks_exact(4)
        .filter_map(|chunk| <[u8; 4]>::try_from(chunk).ok())
        .map(f32::from_le_bytes)
        .collect()
}

impl EmbeddingClient {
    /// Queue changed entity ids into the debounce buffer.
    pub fn queue_changed(&self, ids: impl IntoIterator<Item = String>, now: Instant) {
        match self.debounce.lock() {
            Ok(mut buffer) => buffer.push(ids, now),
            Err(poisoned) => poisoned.into_inner().push(ids, now),
        }
    }

    /// Drain the debounce buffer when due and apply the merged batch.
    /// Returns the pass stats when a batch ran, `None` when nothing
    /// was due.
    pub fn poll_pending(
        &self,
        conn: &rusqlite::Connection,
        now: Instant,
    ) -> Result<Option<EmbeddingPassStats>, EmbedError> {
        let batch = {
            let mut buffer = match self.debounce.lock() {
                Ok(guard) => guard,
                Err(poisoned) => poisoned.into_inner(),
            };
            buffer.drain_if_due(now)
        };
        match batch {
            Some(ids) => self.apply_incremental(conn, &ids).map(Some),
            None => Ok(None),
        }
    }

    /// Re-embed changed entities: delete their embedding rows, run the
    /// population pass over the refreshed queue, then fold fresh rows
    /// (and deletions for ids that no longer resolve) into the cache.
    pub fn apply_incremental(
        &self,
        conn: &rusqlite::Connection,
        changed_ids: &[String],
    ) -> Result<EmbeddingPassStats, EmbedError> {
        if changed_ids.is_empty() {
            return Ok(EmbeddingPassStats::default());
        }
        {
            let tx = conn.unchecked_transaction()?;
            {
                let mut stmt = tx.prepare("DELETE FROM entity_embeddings WHERE entity_id = ?1")?;
                for id in changed_ids {
                    stmt.execute(rusqlite::params![id])?;
                }
            }
            tx.commit()?;
        }
        // Budget covers the changed set plus slack for other stale rows
        // the queue may legitimately drain alongside.
        let budget = changed_ids.len().saturating_add(64);
        let stats = run_embedding_pass(conn, &*self.provider, self.batch_size, budget)?;

        let mut upserts: Vec<(String, Vec<f32>)> = Vec::new();
        {
            let mut stmt = conn.prepare(
                "SELECT embedding FROM entity_embeddings \
                 WHERE entity_id = ?1 AND model_name = ?2",
            )?;
            for id in changed_ids {
                let row: Result<Vec<u8>, rusqlite::Error> = stmt
                    .query_row(rusqlite::params![id, self.provider.model_name()], |r| {
                        r.get(0)
                    });
                if let Ok(blob) = row {
                    upserts.push((id.clone(), blob_to_f32s(&blob)));
                }
            }
        }
        // Only ids with no fresh DB row count as deleted (the cache
        // applies deletions after upserts, so re-embedded ids must not
        // appear in both lists).
        let found: std::collections::HashSet<&str> =
            upserts.iter().map(|(id, _)| id.as_str()).collect();
        let deleted_ids: Vec<String> = changed_ids
            .iter()
            .filter(|id| !found.contains(id.as_str()))
            .cloned()
            .collect();
        self.searcher.apply_updates(&upserts, &deleted_ids)?;
        if let Ok(snapshot) = status_snapshot(conn) {
            self.total_entities.store(
                usize::try_from(snapshot.total).unwrap_or(usize::MAX),
                Ordering::SeqCst,
            );
        }
        Ok(stats)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debounce_merges_within_window() {
        let mut buffer = DebounceBuffer::with_window(Duration::from_millis(500));
        let t0 = Instant::now();
        buffer.push(["a".to_string(), "b".to_string()], t0);
        buffer.push(
            ["b".to_string(), "c".to_string()],
            t0 + Duration::from_millis(400),
        );
        // Not due yet at +400ms.
        assert!(buffer
            .drain_if_due(t0 + Duration::from_millis(400))
            .is_none());
        assert_eq!(buffer.pending_count(), 4);
        // Due at +500ms: one merged, deduplicated batch.
        let batch = buffer
            .drain_if_due(t0 + Duration::from_millis(500))
            .expect("due");
        assert_eq!(batch, vec!["a", "b", "c"]);
        assert_eq!(buffer.pending_count(), 0);
        // Buffer restarts cleanly: next push starts a fresh window.
        buffer.push(["d".to_string()], t0 + Duration::from_millis(600));
        assert!(buffer
            .drain_if_due(t0 + Duration::from_millis(600))
            .is_none());
    }
}
