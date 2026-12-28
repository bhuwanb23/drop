//! Session embedding client (sub-phase 2.6): wraps the Phase 1.5
//! knowledge-crate embedding machinery — providers, population pass,
//! in-memory cache, semantic searcher — with session concerns:
//! tier-based provider selection, a background population pass, an
//! incremental updater, per-batch trace events, and session-overhead
//! token accounting (kept out of the per-task `BudgetTracker`).

pub mod populate;
pub mod updater;

use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use agent_core::config::OllamaConfig;
use agent_core::trace::{TraceEvent, Tracer};
use agent_core::types::SessionId;
use knowledge::embed::{
    status_snapshot, EmbedError, EmbeddingCache, EmbeddingPassStats, EmbeddingProvider,
    FastembedProvider, OllamaProvider, ProviderKind, SemanticResult, SemanticSearcher,
};

pub use crate::embedding::updater::DebounceBuffer;
use crate::ollama::tiers::{EmbeddingModelSelection, TierAssignment};

/// Decorator over any [`EmbeddingProvider`]: times each batch, accrues
/// reported prompt tokens into the session-overhead counter, and emits
/// one `EmbeddingBatchCompleted` trace event per successful batch.
pub struct RecordingProvider {
    inner: Arc<dyn EmbeddingProvider>,
    tracer: Arc<Tracer>,
    overhead: Arc<AtomicU64>,
}

impl RecordingProvider {
    pub fn new(
        inner: Arc<dyn EmbeddingProvider>,
        tracer: Arc<Tracer>,
        overhead: Arc<AtomicU64>,
    ) -> Self {
        Self {
            inner,
            tracer,
            overhead,
        }
    }
}

impl EmbeddingProvider for RecordingProvider {
    fn model_name(&self) -> &str {
        self.inner.model_name()
    }

    fn dimensions(&self) -> usize {
        self.inner.dimensions()
    }

    fn asymmetric(&self) -> bool {
        self.inner.asymmetric()
    }

    fn embed_batch(&self, texts: &[String]) -> Result<Vec<Vec<f32>>, EmbedError> {
        let started = Instant::now();
        let result = self.inner.embed_batch(texts);
        let duration = started.elapsed();
        if result.is_ok() {
            let tokens = self.inner.last_prompt_tokens();
            self.overhead.fetch_add(u64::from(tokens), Ordering::SeqCst);
            let duration_ms = u64::try_from(duration.as_millis()).unwrap_or(u64::MAX);
            let entities_per_second = if duration.as_secs_f32() > 0.0 {
                texts.len() as f32 / duration.as_secs_f32()
            } else {
                0.0
            };
            let _ = self.tracer.record(TraceEvent::EmbeddingBatchCompleted {
                batch_size: u32::try_from(texts.len()).unwrap_or(u32::MAX),
                model_name: self.inner.model_name().to_string(),
                prompt_tokens: tokens,
                duration_ms,
                entities_per_second,
            });
        }
        result
    }

    fn last_prompt_tokens(&self) -> u32 {
        self.inner.last_prompt_tokens()
    }
}

/// Pure tier-selection mapping (guide test 11 asserts this without
/// loading any model): the tier assignment already encodes the
/// provider decision from the Phase 2.2 health check.
pub fn select_kind(selection: &EmbeddingModelSelection) -> ProviderKind {
    match selection {
        EmbeddingModelSelection::Ollama(_) => ProviderKind::Ollama,
        EmbeddingModelSelection::Fastembed => ProviderKind::Fastembed,
    }
}

/// Session-scoped embedding pipeline: provider + loaded searcher +
/// population/updater state. Held in `Arc` by the session (run.rs);
/// the Phase 3 harness drives turns through it.
pub struct EmbeddingClient {
    provider: Arc<dyn EmbeddingProvider>,
    searcher: Arc<SemanticSearcher>,
    #[allow(dead_code)]
    tracer: Arc<Tracer>,
    overhead: Arc<AtomicU64>,
    population_complete: Arc<AtomicBool>,
    population_handle: Mutex<Option<std::thread::JoinHandle<EmbeddingPassStats>>>,
    cache_needs_rebuild: bool,
    total_entities: AtomicUsize,
    batch_size: usize,
    debounce: Mutex<DebounceBuffer>,
}

impl EmbeddingClient {
    /// Build from the tier assignment: select the provider, load the
    /// cache from SQLite, and detect a stale-model cache. Fails only
    /// on DB/provider-init errors; the caller degrades to no-semantic
    /// search rather than aborting the session.
    pub fn new(
        tier: &TierAssignment,
        ollama_cfg: &OllamaConfig,
        models_cache: &Path,
        conn: &rusqlite::Connection,
        tracer: Arc<Tracer>,
        batch_size: u32,
    ) -> Result<Self, EmbedError> {
        let inner: Arc<dyn EmbeddingProvider> = match &tier.embedding_model {
            EmbeddingModelSelection::Ollama(name) => {
                let provider = OllamaProvider::with_model(ollama_cfg, name.clone());
                if ollama_cfg.pull_on_start {
                    match provider.pull_model() {
                        Ok(()) => Arc::new(provider),
                        Err(err) => {
                            log::warn!(
                                "embedding model pull failed ({err}); falling back to fastembed"
                            );
                            Arc::new(FastembedProvider::new(models_cache)?)
                        }
                    }
                } else {
                    Arc::new(provider)
                }
            }
            EmbeddingModelSelection::Fastembed => Arc::new(FastembedProvider::new(models_cache)?),
        };
        Self::build(inner, tracer, batch_size, conn)
    }

    /// Test/fake constructor: wrap an existing provider with an empty
    /// cache (no DB). Production code uses [`Self::new`].
    pub fn with_provider(
        provider: Arc<dyn EmbeddingProvider>,
        tracer: Arc<Tracer>,
        batch_size: u32,
    ) -> Self {
        let overhead = Arc::new(AtomicU64::new(0));
        let recording = Arc::new(RecordingProvider::new(
            provider,
            tracer.clone(),
            overhead.clone(),
        ));
        let searcher = Arc::new(SemanticSearcher::new(
            recording.clone(),
            EmbeddingCache::empty(recording.model_name()),
        ));
        Self::assemble(
            recording, searcher, tracer, overhead, false, 0, false, batch_size,
        )
    }

    fn build(
        inner: Arc<dyn EmbeddingProvider>,
        tracer: Arc<Tracer>,
        batch_size: u32,
        conn: &rusqlite::Connection,
    ) -> Result<Self, EmbedError> {
        let overhead = Arc::new(AtomicU64::new(0));
        let recording = Arc::new(RecordingProvider::new(
            inner,
            tracer.clone(),
            overhead.clone(),
        ));
        let snapshot = status_snapshot(conn)?;
        let cache_needs_rebuild =
            snapshot.embedded > 0 && snapshot.model_name.as_deref() != Some(recording.model_name());
        if cache_needs_rebuild {
            log::warn!(
                "embedding model changed (stored: {:?}, active: {}); \
                 re-embedding all entities under the new model",
                snapshot.model_name,
                recording.model_name()
            );
        }
        let complete = snapshot.missing == 0 && snapshot.stale == 0;
        let total = usize::try_from(snapshot.total).unwrap_or(usize::MAX);
        let searcher = Arc::new(SemanticSearcher::load_for_session(conn, recording.clone())?);
        Ok(Self::assemble(
            recording,
            searcher,
            tracer,
            overhead,
            cache_needs_rebuild,
            total,
            complete,
            batch_size,
        ))
    }

    #[allow(clippy::too_many_arguments)]
    fn assemble(
        provider: Arc<dyn EmbeddingProvider>,
        searcher: Arc<SemanticSearcher>,
        tracer: Arc<Tracer>,
        overhead: Arc<AtomicU64>,
        cache_needs_rebuild: bool,
        total: usize,
        complete: bool,
        batch_size: u32,
    ) -> Self {
        Self {
            provider,
            searcher,
            tracer,
            overhead,
            population_complete: Arc::new(AtomicBool::new(complete)),
            population_handle: Mutex::new(None),
            cache_needs_rebuild,
            total_entities: AtomicUsize::new(total),
            batch_size: usize::try_from(batch_size.max(1)).unwrap_or(1),
            debounce: Mutex::new(DebounceBuffer::default()),
        }
    }

    /// Embed texts in `batch_size` chunks through the recording
    /// provider (trace + overhead accrue per chunk).
    pub fn embed_texts(&self, texts: &[String]) -> Result<Vec<Vec<f32>>, EmbedError> {
        let mut out = Vec::with_capacity(texts.len());
        for chunk in texts.chunks(self.batch_size.max(1)) {
            let vectors = self.provider.embed_batch(chunk)?;
            if vectors.len() != chunk.len() {
                return Err(EmbedError::Provider(format!(
                    "provider returned {} vectors for {} texts",
                    vectors.len(),
                    chunk.len()
                )));
            }
            out.extend(vectors);
        }
        Ok(out)
    }

    /// Semantic search with population coverage: `(results, coverage)`
    /// where coverage is `valid_count / total_entities` (1.0 when the
    /// corpus is empty). Partial results are correct for whatever is
    /// embedded so far.
    pub fn search(
        &self,
        query: &str,
        limit: usize,
    ) -> Result<(Vec<SemanticResult>, f32), EmbedError> {
        let results = self.searcher.search(query, limit, None)?;
        Ok((results, self.coverage()))
    }

    /// Fraction of entities with embeddings in the in-memory cache.
    pub fn coverage(&self) -> f32 {
        let total = self.total_entities.load(Ordering::SeqCst);
        if total == 0 {
            return 1.0;
        }
        let valid = self.searcher.valid_count().min(total);
        valid as f32 / total as f32
    }

    /// Block until the population pass finishes or `timeout` elapses;
    /// returns whether population is complete. This is the Phase 3
    /// `search_code` synchronization point.
    pub fn wait_for_population(&self, timeout: Duration) -> bool {
        let started = Instant::now();
        loop {
            if self.population_complete.load(Ordering::Acquire) {
                return true;
            }
            if started.elapsed() >= timeout {
                return self.population_complete.load(Ordering::Acquire);
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// Accumulated embedding prompt tokens (session overhead, never
    /// charged to the per-task `BudgetTracker`).
    pub fn overhead_tokens(&self) -> u64 {
        self.overhead.load(Ordering::SeqCst)
    }

    /// Persist accumulated overhead onto the sessions row.
    pub fn flush_overhead(
        &self,
        conn: &rusqlite::Connection,
        session_id: &SessionId,
    ) -> Result<(), EmbedError> {
        let value = i64::try_from(self.overhead_tokens()).unwrap_or(i64::MAX);
        conn.execute(
            "UPDATE sessions SET overhead_tokens = ?1 WHERE session_id = ?2",
            rusqlite::params![value, session_id.to_string()],
        )?;
        Ok(())
    }

    pub fn model_name(&self) -> &str {
        self.provider.model_name()
    }

    pub fn dimensions(&self) -> usize {
        self.provider.dimensions()
    }

    pub fn cache_needs_rebuild(&self) -> bool {
        self.cache_needs_rebuild
    }

    pub fn valid_count(&self) -> usize {
        self.searcher.valid_count()
    }

    pub fn population_complete(&self) -> bool {
        self.population_complete.load(Ordering::Acquire)
    }

    pub fn batch_size(&self) -> usize {
        self.batch_size
    }

    /// The underlying searcher (Phase 3 hybrid search consumes this).
    pub fn searcher(&self) -> &Arc<SemanticSearcher> {
        &self.searcher
    }

    /// The recording-wrapped provider (population/updater pass through it).
    pub fn provider(&self) -> &Arc<dyn EmbeddingProvider> {
        &self.provider
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use knowledge::embed::FakeEmbedder;

    #[test]
    fn select_kind_mapping() {
        assert_eq!(
            select_kind(&EmbeddingModelSelection::Ollama("nomic-embed-text".into())),
            ProviderKind::Ollama
        );
        assert_eq!(
            select_kind(&EmbeddingModelSelection::Fastembed),
            ProviderKind::Fastembed
        );
    }

    #[test]
    fn recording_provider_accrues_overhead() {
        let tracer = Arc::new(Tracer::in_memory(SessionId::new(), None, None).unwrap());
        let overhead = Arc::new(AtomicU64::new(0));
        let fake = FakeEmbedder::new("fake-rec", 8, false);
        let recording = RecordingProvider::new(Arc::new(fake), tracer, overhead.clone());
        let texts = vec!["alpha".to_string(), "beta".to_string()];
        let vectors = recording.embed_batch(&texts).unwrap();
        assert_eq!(vectors.len(), 2);
        // FakeEmbedder reports no prompt tokens; accrual stays 0 but the
        // wrapper must not invent tokens.
        assert_eq!(overhead.load(Ordering::SeqCst), 0);
    }
}
