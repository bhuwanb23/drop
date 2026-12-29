//! Background session-start population (sub-phase 2.6): drains the
//! Phase 1.5 priority queue in chunks on a spawned thread with its own
//! DB connection (the 1.12 reindex pattern), then refreshes the
//! in-memory cache and flips `population_complete`.

use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::Arc;

use agent_core::db;
use agent_core::trace::StateUpdate;
use knowledge::embed::{run_embedding_pass, status_snapshot, EmbeddingPassStats};

use super::EmbeddingClient;

/// Entities drained per population chunk (queue budget per pass call).
const POPULATION_CHUNK: usize = 512;

impl EmbeddingClient {
    /// Spawn the population thread. Returns `false` when a population
    /// pass was already spawned for this client.
    pub fn spawn_population(self: &Arc<Self>, db_path: PathBuf) -> bool {
        let mut slot = match self.population_handle.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        if slot.is_some() {
            return false;
        }
        let client = Arc::clone(self);
        let handle = std::thread::spawn(move || match db::open(&db_path) {
            Ok(conn) => client.run_population(&conn),
            Err(err) => {
                log::warn!("embedding population: cannot open DB {db_path:?}: {err}");
                client.population_complete.store(true, Ordering::Release);
                EmbeddingPassStats::default()
            }
        });
        *slot = Some(handle);
        true
    }

    /// Synchronous population over an existing connection: chunked
    /// `run_embedding_pass` until a chunk makes no progress (failed
    /// batches stay queued for the next session, never retried inline),
    /// then cache refresh + completion flag.
    pub fn run_population(&self, conn: &rusqlite::Connection) -> EmbeddingPassStats {
        let mut total = EmbeddingPassStats::default();
        let started = std::time::Instant::now();
        let valid_at_start = self.valid_count();
        loop {
            let stats = match run_embedding_pass(
                conn,
                &*self.provider,
                self.batch_size,
                POPULATION_CHUNK,
            ) {
                Ok(stats) => stats,
                Err(err) => {
                    log::warn!("embedding population pass failed: {err}");
                    break;
                }
            };
            total.embedded += stats.embedded;
            total.invalid_skipped += stats.invalid_skipped;
            total.failed_batches += stats.failed_batches;
            log::debug!(
                "embedding population progress: {} embedded this session (chunk run {}ms)",
                total.embedded,
                stats.duration_ms
            );
            self.tracer.send_state(StateUpdate::EmbeddingProgress {
                completed: u32::try_from(valid_at_start + total.embedded as usize)
                    .unwrap_or(u32::MAX),
                total: u32::try_from(self.total_entities.load(Ordering::SeqCst))
                    .unwrap_or(u32::MAX),
                model_name: self.model_name().to_string(),
            });
            if stats.embedded == 0 && stats.invalid_skipped == 0 {
                break;
            }
        }
        total.duration_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);

        if let Err(err) = self.searcher.refresh(conn) {
            log::warn!("embedding cache refresh after population failed: {err}");
        }
        if let Ok(snapshot) = status_snapshot(conn) {
            self.total_entities.store(
                usize::try_from(snapshot.total).unwrap_or(usize::MAX),
                Ordering::SeqCst,
            );
        }
        self.tracer.send_state(StateUpdate::EmbeddingComplete {
            total: u32::try_from(self.total_entities.load(Ordering::SeqCst)).unwrap_or(u32::MAX),
            model_name: self.model_name().to_string(),
            duration_seconds: u32::try_from(total.duration_ms / 1000).unwrap_or(u32::MAX),
        });
        self.population_complete.store(true, Ordering::Release);
        total
    }
}
