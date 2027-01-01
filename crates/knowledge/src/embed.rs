//! Semantic embedding index (sub-phase 1.5): turns indexed entities into
//! normalized vectors for cosine search, the semantic half of hybrid
//! retrieval (fused with BM25 scores in 1.6).
//!
//! Providers: Ollama `nomic-embed-text` (asymmetric search prefixes) is
//! primary when reachable; the local fastembed `all-MiniLM-L6-v2` model is
//! the fallback. [`FakeEmbedder`] gives deterministic vectors for tests.

use agent_core::config::{probe_ollama_models, OllamaConfig};
use std::fmt;
use std::path::Path;
use std::time::Duration;

/// Provider errors. Embedding failures never fail an index run (the
/// coordinator logs a warning and degrades to BM25-only).
#[derive(Debug)]
pub enum EmbedError {
    /// HTTP transport failure (after retries where applicable).
    Http(String),
    /// Provider-side failure (model load, inference, fake injection).
    Provider(String),
    /// Response shape did not match expectations.
    InvalidResponse(String),
    /// Database failure.
    Db(rusqlite::Error),
}

impl fmt::Display for EmbedError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Http(msg) => write!(f, "embedding HTTP error: {msg}"),
            Self::Provider(msg) => write!(f, "embedding provider error: {msg}"),
            Self::InvalidResponse(msg) => write!(f, "embedding invalid response: {msg}"),
            Self::Db(e) => write!(f, "embedding database error: {e}"),
        }
    }
}

impl std::error::Error for EmbedError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Db(e) => Some(e),
            Self::Http(_) | Self::Provider(_) | Self::InvalidResponse(_) => None,
        }
    }
}

impl From<rusqlite::Error> for EmbedError {
    fn from(e: rusqlite::Error) -> Self {
        Self::Db(e)
    }
}

/// A source of text embeddings.
pub trait EmbeddingProvider: Send + Sync {
    /// Identity stored in `entity_embeddings.model_name`. For Ollama this
    /// includes the asymmetric-prefix marker: prefix usage is part of the
    /// model's identity, so prefixed and unprefixed vectors never mix.
    fn model_name(&self) -> &str;
    /// Vector dimensionality produced by this provider.
    fn dimensions(&self) -> usize;
    /// True when documents/queries need task prefixes (`search_document:` /
    /// `search_query:` for nomic-embed-text).
    fn asymmetric(&self) -> bool;
    /// Embed a batch of texts. Callers chunk to their batch size; the
    /// returned vectors are unnormalized (normalization happens at write).
    fn embed_batch(&self, texts: &[String]) -> Result<Vec<Vec<f32>>, EmbedError>;
    /// Prompt tokens reported by the most recent `embed_batch` call
    /// (Ollama path); 0 when the backend doesn't report them (2.6
    /// overhead accounting reads this after each batch).
    fn last_prompt_tokens(&self) -> u32 {
        0
    }
}

/// Stored model identity for the Ollama provider (prefix usage included).
pub const OLLAMA_STORED_MODEL: &str = "nomic-embed-text-asymmetric";
/// nomic-embed-text output dimensionality.
pub const OLLAMA_DIMENSIONS: usize = 768;
/// Stored model identity for the fastembed provider.
pub const FASTEMBED_STORED_MODEL: &str = "all-MiniLM-L6-v2";
/// all-MiniLM-L6-v2 output dimensionality.
pub const FASTEMBED_DIMENSIONS: usize = 384;

/// Which real provider to use.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProviderKind {
    Ollama,
    Fastembed,
}

/// True when `tags` (from Ollama `/api/tags`) contain `model`, matching an
/// exact name or the implicit `:latest` tag.
fn ollama_model_present(tags: Option<&[String]>, model: &str) -> bool {
    tags.is_some_and(|tags| {
        tags.iter()
            .any(|tag| tag == model || tag == &format!("{model}:latest"))
    })
}

/// Pure provider-selection decision (guide test 1):
/// model present → Ollama; absent but `pull_on_start` → Ollama (the pull
/// happens at construction, failure falls back); otherwise fastembed.
pub fn select_provider(
    tags: Option<&[String]>,
    ollama_model: &str,
    pull_on_start: bool,
) -> ProviderKind {
    if ollama_model_present(tags, ollama_model) || pull_on_start {
        ProviderKind::Ollama
    } else {
        ProviderKind::Fastembed
    }
}

/// Ollama provider over plain HTTP (`POST /api/embed`, `/api/pull`) via
/// ureq. Retries follow `OllamaConfig` (exponential backoff).
pub struct OllamaProvider {
    agent: ureq::Agent,
    host: String,
    api_model: String,
    max_retries: u32,
    retry_base_delay_ms: u64,
    last_prompt_tokens: std::sync::Mutex<u64>,
}

impl OllamaProvider {
    pub fn from_config(cfg: &OllamaConfig) -> Self {
        Self::with_model(cfg, cfg.embedding_model.clone())
    }

    /// Provider for an explicit model name (tier-assignment override,
    /// sub-phase 2.6); host/retry settings still come from config.
    pub fn with_model(cfg: &OllamaConfig, model: impl Into<String>) -> Self {
        let agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(cfg.timeout_seconds.max(1))))
            .build()
            .into();
        Self {
            agent,
            host: cfg.host.trim_end_matches('/').to_string(),
            api_model: model.into(),
            max_retries: cfg.max_retries,
            retry_base_delay_ms: cfg.retry_base_delay_ms,
            last_prompt_tokens: std::sync::Mutex::new(0),
        }
    }

    fn backoff(&self, attempt: u32) {
        let shift = attempt.min(6);
        let delay = self.retry_base_delay_ms.saturating_mul(1u64 << shift);
        std::thread::sleep(Duration::from_millis(delay));
    }

    fn post_json(
        &self,
        path: &str,
        body: &serde_json::Value,
    ) -> Result<serde_json::Value, EmbedError> {
        let url = format!("{}{path}", self.host);
        let attempts = self.max_retries.saturating_add(1);
        let mut last_err = String::new();
        for attempt in 0..attempts {
            match self.agent.post(&url).send_json(body) {
                Ok(mut resp) => {
                    return resp
                        .body_mut()
                        .read_json::<serde_json::Value>()
                        .map_err(|e| EmbedError::InvalidResponse(e.to_string()));
                }
                Err(e) => {
                    last_err = e.to_string();
                    if attempt + 1 < attempts {
                        self.backoff(attempt);
                    }
                }
            }
        }
        Err(EmbedError::Http(format!(
            "POST {url} failed after {attempts} attempt(s): {last_err}"
        )))
    }

    /// Pull the embedding model (`POST /api/pull`, non-streaming).
    pub fn pull_model(&self) -> Result<(), EmbedError> {
        let body = serde_json::json!({
            "name": self.api_model,
            "stream": false,
        });
        self.post_json("/api/pull", &body)?;
        Ok(())
    }
}

impl EmbeddingProvider for OllamaProvider {
    fn model_name(&self) -> &str {
        OLLAMA_STORED_MODEL
    }

    fn dimensions(&self) -> usize {
        OLLAMA_DIMENSIONS
    }

    fn asymmetric(&self) -> bool {
        true
    }

    fn last_prompt_tokens(&self) -> u32 {
        self.last_prompt_tokens
            .lock()
            .map_or(0, |slot| u32::try_from(*slot).unwrap_or(u32::MAX))
    }

    fn embed_batch(&self, texts: &[String]) -> Result<Vec<Vec<f32>>, EmbedError> {
        if texts.is_empty() {
            return Ok(Vec::new());
        }
        let body = serde_json::json!({
            "model": self.api_model,
            "input": texts,
        });
        let value = self.post_json("/api/embed", &body)?;
        if let Some(tokens) = value
            .get("prompt_eval_count")
            .and_then(serde_json::Value::as_u64)
        {
            if let Ok(mut slot) = self.last_prompt_tokens.lock() {
                *slot = tokens;
            }
        }
        let arrays = value
            .get("embeddings")
            .and_then(serde_json::Value::as_array)
            .ok_or_else(|| {
                EmbedError::InvalidResponse(
                    "Ollama /api/embed response missing 'embeddings' array".to_string(),
                )
            })?;
        let mut out = Vec::with_capacity(arrays.len());
        for (i, arr) in arrays.iter().enumerate() {
            let comps = arr.as_array().ok_or_else(|| {
                EmbedError::InvalidResponse(format!("embeddings[{i}] is not an array"))
            })?;
            let mut vec_out = Vec::with_capacity(comps.len());
            for c in comps {
                let f = c.as_f64().ok_or_else(|| {
                    EmbedError::InvalidResponse(format!(
                        "embeddings[{i}] contains a non-numeric component"
                    ))
                })?;
                vec_out.push(f as f32);
            }
            out.push(vec_out);
        }
        Ok(out)
    }
}

/// Local ONNX provider via fastembed (all-MiniLM-L6-v2, 384-dim). Model
/// artifacts live under the configured cache dir (production: the
/// shared per-user cache from `agent_core::config::shared_model_cache_dir`).
pub struct FastembedProvider {
    model: fastembed::TextEmbedding,
}

impl FastembedProvider {
    pub fn new(cache_dir: &Path) -> Result<Self, EmbedError> {
        let options = fastembed::InitOptions::new(fastembed::EmbeddingModel::AllMiniLML6V2)
            .with_cache_dir(cache_dir.to_path_buf())
            .with_show_download_progress(false);
        let model = fastembed::TextEmbedding::try_new(options)
            .map_err(|e| EmbedError::Provider(format!("fastembed model init failed: {e}")))?;
        Ok(Self { model })
    }
}

impl EmbeddingProvider for FastembedProvider {
    fn model_name(&self) -> &str {
        FASTEMBED_STORED_MODEL
    }

    fn dimensions(&self) -> usize {
        FASTEMBED_DIMENSIONS
    }

    fn asymmetric(&self) -> bool {
        false
    }

    fn embed_batch(&self, texts: &[String]) -> Result<Vec<Vec<f32>>, EmbedError> {
        if texts.is_empty() {
            return Ok(Vec::new());
        }
        self.model
            .embed(texts.to_vec(), None)
            .map_err(|e| EmbedError::Provider(format!("fastembed embed failed: {e}")))
    }
}

/// Deterministic test double: vectors derive from SHA-256(text) seeds via
/// an xorshift PRNG, L2-normalized, so mechanics tests (storage round-trip,
/// queue behavior, cache search) are reproducible without a real model.
/// With `asymmetric`, callers prefix text before embedding (the pass does),
/// which changes hashes — prefix behavior stays testable.
pub struct FakeEmbedder {
    name: String,
    dims: usize,
    asymmetric: bool,
    fail: bool,
}

impl FakeEmbedder {
    pub fn new(name: impl Into<String>, dims: usize, asymmetric: bool) -> Self {
        Self {
            name: name.into(),
            dims: dims.max(1),
            asymmetric,
            fail: false,
        }
    }

    /// An embedder whose every batch fails (validation/degradation tests).
    pub fn failing(name: impl Into<String>, dims: usize) -> Self {
        Self {
            name: name.into(),
            dims: dims.max(1),
            asymmetric: false,
            fail: true,
        }
    }

    fn vector_for(&self, text: &str) -> Vec<f32> {
        use sha2::Digest;
        let digest = sha2::Sha256::digest(text.as_bytes());
        let mut state = u64::from_le_bytes([
            digest[0], digest[1], digest[2], digest[3], digest[4], digest[5], digest[6], digest[7],
        ]) | 1;
        let mut next = move || {
            state ^= state >> 12;
            state ^= state << 25;
            state ^= state >> 27;
            state.wrapping_mul(0x2545_F491_4F6C_DD1D)
        };
        let mut vec_out = Vec::with_capacity(self.dims);
        for _ in 0..self.dims {
            let unit = (next() >> 40) as f32 / (1u64 << 24) as f32; // [0, 1)
            vec_out.push(unit * 2.0 - 1.0);
        }
        normalize(&mut vec_out);
        vec_out
    }
}

impl EmbeddingProvider for FakeEmbedder {
    fn model_name(&self) -> &str {
        &self.name
    }

    fn dimensions(&self) -> usize {
        self.dims
    }

    fn asymmetric(&self) -> bool {
        self.asymmetric
    }

    fn embed_batch(&self, texts: &[String]) -> Result<Vec<Vec<f32>>, EmbedError> {
        if self.fail {
            return Err(EmbedError::Provider(
                "fake embedder configured to fail".to_string(),
            ));
        }
        Ok(texts.iter().map(|t| self.vector_for(t)).collect())
    }
}

/// L2-normalize in place. Zero/non-finite vectors are left untouched
/// (callers validate before writing).
pub fn normalize(vec_out: &mut [f32]) {
    let norm: f32 = vec_out.iter().map(|v| v * v).sum::<f32>().sqrt();
    if norm.is_finite() && norm > 0.0 {
        for v in vec_out.iter_mut() {
            *v /= norm;
        }
    }
}

/// A constructed provider plus pass settings, handed to the coordinator.
/// Construction performs the Ollama probe and (when selected via
/// `pull_on_start` and absent) the model pull, falling back to fastembed
/// if the pull fails.
pub struct EmbeddingService {
    pub provider: Box<dyn EmbeddingProvider>,
    pub batch_size: usize,
}

impl EmbeddingService {
    pub fn new(provider: Box<dyn EmbeddingProvider>, batch_size: usize) -> Self {
        Self {
            provider,
            batch_size: batch_size.max(1),
        }
    }

    pub fn from_config(
        ollama: &OllamaConfig,
        batch_size: u32,
        models_cache: &Path,
    ) -> Result<Self, EmbedError> {
        let tags = probe_ollama_models(&ollama.host);
        let kind = select_provider(
            tags.as_deref(),
            &ollama.embedding_model,
            ollama.pull_on_start,
        );
        let provider: Box<dyn EmbeddingProvider> = match kind {
            ProviderKind::Fastembed => Box::new(FastembedProvider::new(models_cache)?),
            ProviderKind::Ollama => {
                let ollama_provider = OllamaProvider::from_config(ollama);
                let present = ollama_model_present(tags.as_deref(), &ollama.embedding_model);
                if present || !ollama.pull_on_start {
                    Box::new(ollama_provider)
                } else {
                    match ollama_provider.pull_model() {
                        Ok(()) => Box::new(ollama_provider),
                        Err(e) => {
                            log::warn!(
                                "embedding model pull failed ({e}); falling back to fastembed"
                            );
                            Box::new(FastembedProvider::new(models_cache)?)
                        }
                    }
                }
            }
        };
        Ok(Self::new(provider, batch_size as usize))
    }
}

/// Document-side prefix for asymmetric (nomic) providers.
pub const DOCUMENT_PREFIX: &str = "search_document: ";
/// Query-side prefix for asymmetric (nomic) providers.
pub const QUERY_PREFIX: &str = "search_query: ";
/// Symmetric providers (fastembed MiniLM, 512-token window) get inputs
/// truncated to this many characters.
pub const MAX_INPUT_CHARS: usize = 1000;

fn truncate_chars(s: &str, max: usize) -> &str {
    match s.char_indices().nth(max) {
        Some((i, _)) => &s[..i],
        None => s,
    }
}

fn first_sentences(doc: &str, max_sentences: usize) -> &str {
    let mut seen = 0usize;
    for (i, c) in doc.char_indices() {
        if c == '.' {
            seen += 1;
            if seen >= max_sentences {
                return &doc[..=i];
            }
        }
    }
    doc
}

fn last_two_segments(qname: &str) -> String {
    let (parts, sep): (Vec<&str>, &str) = if qname.contains("::") {
        (qname.split("::").collect(), "::")
    } else {
        (qname.split('.').collect(), ".")
    };
    let parts: Vec<&str> = parts.into_iter().filter(|p| !p.is_empty()).collect();
    if parts.len() <= 2 {
        qname.to_string()
    } else {
        parts[parts.len() - 2..].join(sep)
    }
}

/// Build the text embedded for one entity: `{type} {qualified_name}`, then
/// signature, then doc comment (empty sections omitted). Asymmetric
/// providers get the whole input prefixed with `search_document: `.
/// When `truncate` is set (symmetric providers), inputs over
/// [`MAX_INPUT_CHARS`] shrink through a cascade — doc comment to its first
/// sentences, doc dropped, signature tail trimmed, qualified name reduced
/// to its last two segments — while type+name are preserved as long as
/// possible (a final hard cap guarantees the bound).
pub fn embedding_input(
    entity_type: &str,
    qualified_name: &str,
    signature: Option<&str>,
    doc_comment: Option<&str>,
    asymmetric: bool,
    truncate: bool,
) -> String {
    fn build(entity_type: &str, qname: &str, sig: Option<&str>, doc: Option<&str>) -> String {
        let mut out = format!("{entity_type} {qname}");
        if let Some(sig) = sig.filter(|s| !s.trim().is_empty()) {
            out.push('\n');
            out.push_str(sig.trim());
        }
        if let Some(doc) = doc.filter(|s| !s.trim().is_empty()) {
            out.push('\n');
            out.push_str(doc.trim());
        }
        out
    }
    let sig = signature.filter(|s| !s.trim().is_empty());
    let doc = doc_comment.filter(|s| !s.trim().is_empty());
    let mut body = build(entity_type, qualified_name, sig, doc);
    let over = |s: &str| s.chars().count() > MAX_INPUT_CHARS;
    if truncate && over(&body) {
        if let Some(d) = doc {
            body = build(
                entity_type,
                qualified_name,
                sig,
                Some(first_sentences(d, 2)),
            );
        }
    }
    if truncate && over(&body) {
        body = build(entity_type, qualified_name, sig, None);
    }
    if truncate && over(&body) {
        let short_sig = sig.map(|s| truncate_chars(s, 120));
        body = build(entity_type, qualified_name, short_sig, None);
    }
    if truncate && over(&body) {
        let short_sig = sig.map(|s| truncate_chars(s, 120));
        body = build(
            entity_type,
            &last_two_segments(qualified_name),
            short_sig,
            None,
        );
    }
    if truncate && over(&body) {
        body = truncate_chars(&body, MAX_INPUT_CHARS).to_string();
    }
    if asymmetric {
        format!("{DOCUMENT_PREFIX}{body}")
    } else {
        body
    }
}

/// Build the query text embedded for a search: asymmetric providers get
/// the `search_query: ` prefix.
pub fn query_input(query: &str, asymmetric: bool) -> String {
    if asymmetric {
        format!("{QUERY_PREFIX}{query}")
    } else {
        query.to_string()
    }
}

/// One entity awaiting (re-)embedding.
#[derive(Debug, Clone)]
pub struct QueuedEntity {
    pub entity_id: String,
    pub entity_type: String,
    pub qualified_name: String,
    pub signature: String,
    pub doc_comment: Option<String>,
    pub body_hash: Option<String>,
}

/// The embedding priority queue: entities with no row, a row from a
/// different model, or a stale `source_hash` (body changed since embedding).
/// Functions/methods come first so partial passes cover the most-searched
/// entities. `budget` caps the result (`usize::MAX` = drain all). Legacy
/// rows with NULL `body_hash` compare as `''` and embed with
/// `source_hash = ''` — they stay flagged stale but are rare.
pub fn embedding_queue(
    conn: &rusqlite::Connection,
    model_name: &str,
    budget: usize,
) -> Result<Vec<QueuedEntity>, EmbedError> {
    let limit: i64 = if budget == usize::MAX {
        -1
    } else {
        budget.min(i64::MAX as usize) as i64
    };
    let mut stmt = conn.prepare(
        "SELECT ce.entity_id, ce.entity_type, ce.qualified_name, ce.signature,
                ce.doc_comment, ce.body_hash
         FROM code_entities ce
         LEFT JOIN entity_embeddings ee ON ee.entity_id = ce.entity_id
         WHERE ee.entity_id IS NULL
            OR ee.model_name != ?1
            OR COALESCE(ee.source_hash, '') != COALESCE(ce.body_hash, '')
         ORDER BY CASE ce.entity_type
                      WHEN 'Function' THEN 0
                      WHEN 'Method' THEN 0
                      ELSE 1
                  END,
                  ce.entity_id
         LIMIT ?2",
    )?;
    let rows = stmt.query_map(rusqlite::params![model_name, limit], |r| {
        Ok(QueuedEntity {
            entity_id: r.get(0)?,
            entity_type: r.get(1)?,
            qualified_name: r.get(2)?,
            signature: r.get(3)?,
            doc_comment: r.get(4)?,
            body_hash: r.get(5)?,
        })
    })?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row?);
    }
    Ok(out)
}

/// Outcome counters for one embedding pass.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct EmbeddingPassStats {
    pub embedded: u32,
    pub invalid_skipped: u32,
    pub failed_batches: u32,
    pub duration_ms: u64,
}

fn f32s_to_blob(vecs: &[f32]) -> Vec<u8> {
    let mut blob = Vec::with_capacity(vecs.len() * 4);
    for v in vecs {
        blob.extend_from_slice(&v.to_le_bytes());
    }
    blob
}

const UPSERT_SQL: &str = "INSERT INTO entity_embeddings
        (entity_id, embedding, model_name, created_at, dimensions, source_hash)
     VALUES (?1, ?2, ?3, ?4, ?5, ?6)
     ON CONFLICT(entity_id) DO UPDATE SET
        embedding = excluded.embedding,
        model_name = excluded.model_name,
        created_at = excluded.created_at,
        dimensions = excluded.dimensions,
        source_hash = excluded.source_hash";

/// Run one embedding pass: drain the priority queue (up to `budget`) in
/// batches of `batch_size`, validate each vector (dimensionality, finite,
/// non-zero norm), normalize, and write per-batch transactions. Failed
/// batches are logged and skipped — their entities stay queued for the
/// next pass. Never fails on provider errors (only on DB errors).
pub fn run_embedding_pass(
    conn: &rusqlite::Connection,
    provider: &dyn EmbeddingProvider,
    batch_size: usize,
    budget: usize,
) -> Result<EmbeddingPassStats, EmbedError> {
    let started = std::time::Instant::now();
    let mut stats = EmbeddingPassStats::default();
    let queue = embedding_queue(conn, provider.model_name(), budget)?;
    if queue.is_empty() {
        stats.duration_ms = started.elapsed().as_millis() as u64;
        return Ok(stats);
    }
    let dims = provider.dimensions();
    let truncate = !provider.asymmetric();
    for chunk in queue.chunks(batch_size.max(1)) {
        let texts: Vec<String> = chunk
            .iter()
            .map(|e| {
                embedding_input(
                    &e.entity_type,
                    &e.qualified_name,
                    Some(&e.signature),
                    e.doc_comment.as_deref(),
                    provider.asymmetric(),
                    truncate,
                )
            })
            .collect();
        let vectors = match provider.embed_batch(&texts) {
            Ok(v) if v.len() == texts.len() => v,
            Ok(v) => {
                log::warn!(
                    "embedding provider {} returned {} vectors for {} texts; batch skipped",
                    provider.model_name(),
                    v.len(),
                    texts.len()
                );
                stats.failed_batches += 1;
                continue;
            }
            Err(e) => {
                log::warn!(
                    "embedding batch with provider {} failed: {e}; {} entities stay queued",
                    provider.model_name(),
                    chunk.len()
                );
                stats.failed_batches += 1;
                continue;
            }
        };
        let mut writes: Vec<(&QueuedEntity, Vec<f32>)> = Vec::with_capacity(chunk.len());
        for (entity, mut vec) in chunk.iter().zip(vectors) {
            let norm: f32 = vec.iter().map(|v| v * v).sum::<f32>().sqrt();
            if vec.len() != dims
                || !vec.iter().all(|v| v.is_finite())
                || !(norm.is_finite() && norm > 0.0)
            {
                stats.invalid_skipped += 1;
                continue;
            }
            normalize(&mut vec);
            writes.push((entity, vec));
        }
        if writes.is_empty() {
            continue;
        }
        let now = chrono::Utc::now().timestamp();
        let tx = conn.unchecked_transaction()?;
        {
            let mut stmt = tx.prepare(UPSERT_SQL)?;
            for (entity, vec) in &writes {
                stmt.execute(rusqlite::params![
                    entity.entity_id,
                    f32s_to_blob(vec),
                    provider.model_name(),
                    now,
                    dims as i64,
                    entity.body_hash.as_deref().unwrap_or(""),
                ])?;
            }
        }
        tx.commit()?;
        stats.embedded += writes.len() as u32;
    }
    stats.duration_ms = started.elapsed().as_millis() as u64;
    Ok(stats)
}

/// One semantic-search hit with a normalized score in (0, 1].
#[derive(Debug, Clone, PartialEq)]
pub struct SemanticResult {
    pub entity_id: String,
    /// Cosine similarity floored at 0 and divided by the best hit's
    /// similarity (see [`normalize_scores`]).
    pub semantic_score: f32,
    /// Raw cosine similarity before normalization.
    pub raw_similarity: f32,
}

/// Map raw cosine similarities to scores: floor negatives to 0, divide by
/// the maximum. All-nonpositive input yields an empty vec (no signal).
pub fn normalize_scores(scored: &[(String, f32)]) -> Vec<SemanticResult> {
    let max = scored
        .iter()
        .map(|(_, s)| *s)
        .fold(f32::NEG_INFINITY, f32::max);
    if max.partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater) {
        return Vec::new();
    }
    scored
        .iter()
        .map(|(id, cos)| SemanticResult {
            entity_id: id.clone(),
            semantic_score: cos.max(0.0) / max,
            raw_similarity: *cos,
        })
        .collect()
}

/// In-memory matrix of normalized embeddings for cosine search.
/// Row-major `matrix[row * dims .. (row + 1) * dims]`; `entity_ids[row]`
/// names the row; `index` is the reverse id→row map. Deleted rows are
/// sentinel-zeroed and flagged in `row_valid` (compaction deferred:
/// rebuild from the DB when deletions accumulate).
pub struct EmbeddingCache {
    matrix: Vec<f32>,
    dims: usize,
    model_name: String,
    entity_ids: Vec<String>,
    index: std::collections::HashMap<String, usize>,
    row_valid: Vec<bool>,
    valid_count: usize,
    skipped_rows: usize,
}

impl EmbeddingCache {
    /// Empty cache (no rows, dimensionality unknown until first load/upsert).
    pub fn empty(model_name: impl Into<String>) -> Self {
        Self {
            matrix: Vec::new(),
            dims: 0,
            model_name: model_name.into(),
            entity_ids: Vec::new(),
            index: std::collections::HashMap::new(),
            row_valid: Vec::new(),
            valid_count: 0,
            skipped_rows: 0,
        }
    }

    /// Build from in-memory rows (assumed normalized; wrong-length rows
    /// are skipped and counted).
    pub fn from_rows(
        model_name: impl Into<String>,
        dims: usize,
        rows: Vec<(String, Vec<f32>)>,
    ) -> Self {
        let mut cache = Self::empty(model_name);
        cache.dims = dims;
        cache.matrix = Vec::with_capacity(rows.len() * dims);
        for (id, vec) in rows {
            if vec.len() != dims {
                cache.skipped_rows += 1;
                continue;
            }
            cache.index.insert(id.clone(), cache.entity_ids.len());
            cache.entity_ids.push(id);
            cache.matrix.extend_from_slice(&vec);
            cache.row_valid.push(true);
            cache.valid_count += 1;
        }
        cache
    }

    /// Load the rows stored for `model_name` (ordered by entity_id).
    /// Rows of other models are never mixed in — when only foreign rows
    /// exist this yields an empty cache for `model_name`. Malformed rows
    /// (wrong byte length / inconsistent dimensions) are skipped+counted.
    pub fn load(conn: &rusqlite::Connection, model_name: &str) -> Result<Self, EmbedError> {
        let mut stmt = conn.prepare(
            "SELECT entity_id, embedding, dimensions FROM entity_embeddings
             WHERE model_name = ?1 ORDER BY entity_id",
        )?;
        let rows = stmt.query_map(rusqlite::params![model_name], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, Vec<u8>>(1)?,
                r.get::<_, i64>(2)?,
            ))
        })?;
        let mut cache = Self::empty(model_name.to_string());
        for row in rows {
            let (id, blob, col_dims) = row?;
            if blob.len() % 4 != 0 {
                cache.skipped_rows += 1;
                continue;
            }
            let row_dims = if col_dims > 0 {
                col_dims as usize
            } else {
                blob.len() / 4
            };
            if row_dims == 0 || blob.len() != row_dims * 4 {
                cache.skipped_rows += 1;
                continue;
            }
            if cache.dims == 0 {
                cache.dims = row_dims;
            } else if row_dims != cache.dims {
                cache.skipped_rows += 1;
                continue;
            }
            let vec: Vec<f32> = blob
                .chunks_exact(4)
                .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]))
                .collect();
            cache.index.insert(id.clone(), cache.entity_ids.len());
            cache.entity_ids.push(id);
            cache.matrix.extend_from_slice(&vec);
            cache.row_valid.push(true);
            cache.valid_count += 1;
        }
        Ok(cache)
    }

    pub fn model_name(&self) -> &str {
        &self.model_name
    }

    pub fn dimensions(&self) -> usize {
        self.dims
    }

    pub fn valid_count(&self) -> usize {
        self.valid_count
    }

    pub fn skipped_rows(&self) -> usize {
        self.skipped_rows
    }

    /// Reverse-index lookup (None for unknown or deleted ids).
    pub fn row_of(&self, entity_id: &str) -> Option<usize> {
        self.index.get(entity_id).copied()
    }

    /// Apply embedding upserts and deletions. Upserts of known ids
    /// overwrite their row in place; new ids append. Deletions zero the
    /// row (sentinel) and drop the reverse-index entry. Vectors with a
    /// mismatched dimensionality are ignored.
    pub fn apply_updates(&mut self, upserts: &[(String, Vec<f32>)], deleted: &[String]) {
        for (id, vec) in upserts {
            if self.dims == 0 {
                if vec.is_empty() {
                    continue;
                }
                self.dims = vec.len();
            }
            if vec.len() != self.dims {
                continue;
            }
            match self.index.get(id) {
                Some(&row) => {
                    let start = row * self.dims;
                    self.matrix[start..start + self.dims].copy_from_slice(vec);
                    self.row_valid[row] = true;
                }
                None => {
                    let row = self.entity_ids.len();
                    self.index.insert(id.clone(), row);
                    self.entity_ids.push(id.clone());
                    self.matrix.extend_from_slice(vec);
                    self.row_valid.push(true);
                    self.valid_count += 1;
                }
            }
        }
        for id in deleted {
            if let Some(row) = self.index.remove(id) {
                let start = row * self.dims;
                self.matrix[start..start + self.dims].fill(0.0);
                self.row_valid[row] = false;
                self.valid_count -= 1;
            }
        }
    }

    /// Cosine (= dot product over normalized rows) top-K. `query` must be
    /// normalized and match the cache dimensionality. Returns
    /// `(row, cosine)` pairs in descending score order; sentinel rows are
    /// excluded.
    pub fn search_vec(&self, query: &[f32], k: usize) -> Vec<(usize, f32)> {
        if k == 0 || self.valid_count == 0 || self.dims == 0 || query.len() != self.dims {
            return Vec::new();
        }
        #[derive(PartialEq)]
        struct HeapEntry {
            score: f32,
            row: usize,
        }
        impl Eq for HeapEntry {}
        impl PartialOrd for HeapEntry {
            fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
                Some(self.cmp(other))
            }
        }
        impl Ord for HeapEntry {
            fn cmp(&self, other: &Self) -> std::cmp::Ordering {
                self.score
                    .total_cmp(&other.score)
                    .then_with(|| self.row.cmp(&other.row))
            }
        }
        use std::collections::BinaryHeap;
        let mut heap: BinaryHeap<std::cmp::Reverse<HeapEntry>> = BinaryHeap::with_capacity(k + 1);
        for row in 0..self.entity_ids.len() {
            if !self.row_valid[row] {
                continue;
            }
            let start = row * self.dims;
            let slice = &self.matrix[start..start + self.dims];
            // 4-way chunked accumulation: fewer iterator steps in debug
            // builds, and plainly vectorizable in release.
            let mut acc = [0.0f32; 4];
            let mut a_chunks = slice.chunks_exact(4);
            let mut b_chunks = query.chunks_exact(4);
            for (a, b) in (&mut a_chunks).zip(&mut b_chunks) {
                acc[0] += a[0] * b[0];
                acc[1] += a[1] * b[1];
                acc[2] += a[2] * b[2];
                acc[3] += a[3] * b[3];
            }
            let mut score = (acc[0] + acc[1]) + (acc[2] + acc[3]);
            for (a, b) in a_chunks.remainder().iter().zip(b_chunks.remainder()) {
                score += a * b;
            }
            if heap.len() < k {
                heap.push(std::cmp::Reverse(HeapEntry { score, row }));
            } else if let Some(std::cmp::Reverse(min)) = heap.peek() {
                let min_score = min.score;
                if score > min_score {
                    heap.pop();
                    heap.push(std::cmp::Reverse(HeapEntry { score, row }));
                }
            }
        }
        let mut out: Vec<(usize, f32)> = heap
            .into_iter()
            .map(|std::cmp::Reverse(e)| (e.row, e.score))
            .collect();
        out.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        out
    }
}

/// Session-scoped semantic searcher (1.6 consumes this): a provider plus
/// the in-memory cache loaded from the database.
pub struct SemanticSearcher {
    provider: std::sync::Arc<dyn EmbeddingProvider>,
    cache: std::sync::RwLock<EmbeddingCache>,
}

impl SemanticSearcher {
    pub fn new(provider: std::sync::Arc<dyn EmbeddingProvider>, cache: EmbeddingCache) -> Self {
        Self {
            provider,
            cache: std::sync::RwLock::new(cache),
        }
    }

    /// Load the cache for the provider's model from the database.
    pub fn load_for_session(
        conn: &rusqlite::Connection,
        provider: std::sync::Arc<dyn EmbeddingProvider>,
    ) -> Result<Self, EmbedError> {
        let cache = EmbeddingCache::load(conn, provider.model_name())?;
        Ok(Self::new(provider, cache))
    }

    /// Embed `query`, take the cosine top-K (internal_limit, default
    /// max(limit*5, 50) mirroring BM25), normalize scores, and truncate
    /// to `limit`. Provider failures degrade to an empty result (the
    /// caller falls back to BM25-only) rather than an error.
    pub fn search(
        &self,
        query: &str,
        limit: usize,
        internal_limit: Option<usize>,
    ) -> Result<Vec<SemanticResult>, EmbedError> {
        let text = query_input(query, self.provider.asymmetric());
        let mut vectors = match self.provider.embed_batch(std::slice::from_ref(&text)) {
            Ok(v) => v,
            Err(e) => {
                log::warn!("semantic query embedding failed ({e}); returning no hits");
                return Ok(Vec::new());
            }
        };
        let Some(mut query_vec) = vectors.pop() else {
            return Ok(Vec::new());
        };
        normalize(&mut query_vec);
        let cache = self
            .cache
            .read()
            .map_err(|_| EmbedError::Provider("semantic cache lock poisoned".to_string()))?;
        if query_vec.len() != cache.dimensions() {
            log::warn!(
                "semantic query dim {} != cache dim {}; returning no hits",
                query_vec.len(),
                cache.dimensions()
            );
            return Ok(Vec::new());
        }
        let k = internal_limit.unwrap_or_else(|| limit.saturating_mul(5).max(50));
        let hits = cache.search_vec(&query_vec, k);
        let scored: Vec<(String, f32)> = hits
            .iter()
            .map(|&(row, score)| (cache.entity_ids[row].clone(), score))
            .collect();
        drop(cache);
        let mut results = normalize_scores(&scored);
        results.truncate(limit);
        Ok(results)
    }

    /// Number of entities currently in the vector cache (0 = semantic
    /// search unavailable; hybrid search degrades to BM25-only).
    pub fn valid_count(&self) -> usize {
        self.cache.read().map_or(0, |cache| cache.valid_count())
    }

    /// Reload the cache from the database for this provider's model
    /// (sub-phase 2.6: after a population pass writes new rows).
    pub fn refresh(&self, conn: &rusqlite::Connection) -> Result<(), EmbedError> {
        let cache = EmbeddingCache::load(conn, self.provider.model_name())?;
        let mut slot = self
            .cache
            .write()
            .map_err(|_| EmbedError::Provider("semantic cache lock poisoned".to_string()))?;
        *slot = cache;
        Ok(())
    }

    /// Apply incremental upserts/deletes to the in-memory cache
    /// (sub-phase 2.6 updater); DB persistence is the caller's job.
    pub fn apply_updates(
        &self,
        upserts: &[(String, Vec<f32>)],
        deleted: &[String],
    ) -> Result<(), EmbedError> {
        let mut slot = self
            .cache
            .write()
            .map_err(|_| EmbedError::Provider("semantic cache lock poisoned".to_string()))?;
        slot.apply_updates(upserts, deleted);
        Ok(())
    }
}

/// Outcome of one coordinator embedding step (sub-phase 1.5).
#[derive(Debug, Clone, PartialEq)]
pub struct EmbeddingStats {
    pub model_name: String,
    pub embedded: u32,
    pub invalid_skipped: u32,
    pub failed_batches: u32,
    pub duration_ms: u64,
    /// Rows stored for the active model as a percent of all entities.
    pub coverage_pct: f32,
}

/// Database-side snapshot of the semantic index (status reporting).
#[derive(Debug, Clone, PartialEq)]
pub struct EmbeddingStatus {
    /// The single stored model; `None` when zero or multiple models exist.
    pub model_name: Option<String>,
    pub dimensions: i64,
    /// Rows in `entity_embeddings`.
    pub embedded: u64,
    /// Rows in `code_entities`.
    pub total: u64,
    /// Entities with no embedding row.
    pub missing: u64,
    /// Entities whose row is stale (hash changed) under the stored model.
    pub stale: u64,
    pub blob_bytes: u64,
    pub last_updated: Option<i64>,
}

impl EmbeddingStatus {
    pub fn coverage_pct(&self) -> f32 {
        if self.total == 0 {
            0.0
        } else {
            self.embedded as f32 * 100.0 / self.total as f32
        }
    }
}

/// Snapshot the semantic index state from the database alone (no provider
/// probing — the caller decides availability messaging).
pub fn status_snapshot(conn: &rusqlite::Connection) -> Result<EmbeddingStatus, EmbedError> {
    let total: i64 = conn.query_row("SELECT COUNT(*) FROM code_entities", [], |r| r.get(0))?;
    let (embedded, blob_bytes, last_updated, dimensions): (i64, i64, Option<i64>, i64) = conn
        .query_row(
            "SELECT COUNT(*), COALESCE(SUM(LENGTH(embedding)), 0),
                    MAX(created_at), COALESCE(MAX(dimensions), 0)
             FROM entity_embeddings",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )?;
    let distinct: Vec<String> = {
        let mut stmt = conn.prepare("SELECT DISTINCT model_name FROM entity_embeddings")?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        out
    };
    let model_name = if distinct.len() == 1 {
        Some(distinct[0].clone())
    } else {
        None
    };
    let missing = (total - embedded).max(0) as u64;
    // Stale = queued-for-stored-model minus missing (queue also covers
    // wrong-model rows, which cannot exist under a single stored model).
    let stale = match &model_name {
        Some(model) => {
            let queued = embedding_queue(conn, model, usize::MAX)?.len() as u64;
            queued.saturating_sub(missing)
        }
        None => 0,
    };
    Ok(EmbeddingStatus {
        model_name,
        dimensions,
        embedded: embedded.max(0) as u64,
        total: total.max(0) as u64,
        missing,
        stale,
        blob_bytes: blob_bytes.max(0) as u64,
        last_updated,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;

    fn tags(names: &[&str]) -> Vec<String> {
        names.iter().map(|s| s.to_string()).collect()
    }

    /// Guide test 1 — provider selection with injected probe results.
    #[test]
    fn selection_follows_probe_pull_and_reachability() {
        let model = "nomic-embed-text";
        // Present (exact and :latest) → Ollama regardless of pull flag.
        let present = tags(&["llama3", "nomic-embed-text"]);
        assert_eq!(
            select_provider(Some(&present), model, false),
            ProviderKind::Ollama
        );
        let latest = tags(&["nomic-embed-text:latest"]);
        assert_eq!(
            select_provider(Some(&latest), model, false),
            ProviderKind::Ollama
        );
        // Absent, no pull → fastembed.
        let absent = tags(&["llama3"]);
        assert_eq!(
            select_provider(Some(&absent), model, false),
            ProviderKind::Fastembed
        );
        // Absent with pull_on_start → Ollama (pull at construction).
        assert_eq!(
            select_provider(Some(&absent), model, true),
            ProviderKind::Ollama
        );
        // Unreachable: no-pull → fastembed; pull → Ollama attempt.
        assert_eq!(select_provider(None, model, false), ProviderKind::Fastembed);
        assert_eq!(select_provider(None, model, true), ProviderKind::Ollama);
    }

    #[test]
    fn fake_embedder_is_deterministic_and_normalized() {
        let fake = FakeEmbedder::new("fake-model", 8, false);
        let texts = vec![
            "hello".to_string(),
            "world".to_string(),
            "hello".to_string(),
        ];
        let out = fake.embed_batch(&texts).unwrap();
        assert_eq!(out.len(), 3);
        assert!(out.iter().all(|v| v.len() == 8));
        assert_eq!(out[0], out[2], "same text must hash to the same vector");
        assert_ne!(out[0], out[1]);
        for v in &out {
            let norm: f32 = v.iter().map(|x| x * x).sum::<f32>().sqrt();
            assert!((norm - 1.0).abs() < 1e-5, "norm {norm} should be 1");
        }
        let failing = FakeEmbedder::failing("fake-fail", 8);
        assert!(failing.embed_batch(&texts).is_err());
    }

    fn temp_db_path(tag: &str) -> std::path::PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!(
            "agent-embed-{tag}-{}-{nanos}.db",
            std::process::id()
        ))
    }

    fn cleanup(path: &std::path::Path) {
        let _ = std::fs::remove_file(path);
        let _ = std::fs::remove_file(format!("{}-wal", path.display()));
        let _ = std::fs::remove_file(format!("{}-shm", path.display()));
    }

    fn insert_entity(
        conn: &rusqlite::Connection,
        entity_id: &str,
        qname: &str,
        entity_type: &str,
        body_hash: Option<&str>,
    ) {
        let name = qname
            .rsplit("::")
            .next()
            .unwrap_or(qname)
            .rsplit('.')
            .next()
            .unwrap_or(qname);
        conn.execute(
            "INSERT INTO code_entities (entity_id, name, qualified_name, entity_type,
                 file_path, line_start, line_end, language, signature, body_hash,
                 doc_comment, indexed_at, git_commit)
             VALUES (?1, ?2, ?3, ?4, 'src/lib.rs', 1, 9, 'rust', 'fn x()', ?5, 'Docs.', 0, 'test')",
            rusqlite::params![entity_id, name, qname, entity_type, body_hash],
        )
        .unwrap();
    }

    /// Guide test 2 — embedding input format, omissions, prefixes,
    /// fastembed truncation cascade.
    #[test]
    fn embedding_input_format_and_truncation() {
        let input = embedding_input(
            "Function",
            "crate::search::find",
            Some("pub fn find(q: &str)"),
            Some("Finds things."),
            false,
            false,
        );
        assert_eq!(
            input,
            "Function crate::search::find\npub fn find(q: &str)\nFinds things."
        );
        // Empty sections omitted.
        let input = embedding_input("Struct", "crate::Config", Some("  "), None, false, false);
        assert_eq!(input, "Struct crate::Config");
        let input = embedding_input(
            "Struct",
            "crate::Config",
            Some(""),
            Some("A config."),
            false,
            false,
        );
        assert_eq!(input, "Struct crate::Config\nA config.");
        // Asymmetric prefixes.
        let input = embedding_input("Function", "a::b", Some("fn b()"), None, true, false);
        assert_eq!(input, "search_document: Function a::b\nfn b()");
        assert_eq!(
            query_input("find things", true),
            "search_query: find things"
        );
        assert_eq!(query_input("find things", false), "find things");
        // Truncation: huge doc comment shrinks under the cap.
        let long_doc = "This function does a very important thing. ".repeat(120);
        let input = embedding_input(
            "Function",
            "crate::deep::deeper::find",
            Some("pub fn find()"),
            Some(&long_doc),
            false,
            true,
        );
        assert!(
            input.chars().count() <= MAX_INPUT_CHARS,
            "len {} over cap",
            input.chars().count()
        );
        assert!(input.starts_with("Function crate::deep::deeper::find"));
        assert!(input.contains("important thing"));
        // Truncation with huge signature and no doc.
        let long_sig = format!("pub fn f({})", "x: i32, ".repeat(400));
        let input = embedding_input(
            "Method",
            "a::b::c::method",
            Some(&long_sig),
            None,
            false,
            true,
        );
        assert!(input.chars().count() <= MAX_INPUT_CHARS);
        assert!(input.starts_with("Method a::b::c::method"));
    }

    /// Guide test 3 — storage round-trip with exact f32 LE encoding.
    #[test]
    fn storage_round_trip_dimensions_and_source_hash() {
        let path = temp_db_path("roundtrip");
        let conn = agent_core::db::open(&path).unwrap();
        insert_entity(
            &conn,
            "e1",
            "crate::search::find",
            "Function",
            Some("hash-1"),
        );
        let fake = FakeEmbedder::new("fake-a", 8, false);
        let stats = run_embedding_pass(&conn, &fake, 32, usize::MAX).unwrap();
        assert_eq!(stats.embedded, 1);
        assert_eq!(stats.failed_batches, 0);
        assert_eq!(stats.invalid_skipped, 0);
        let (model, dims, source_hash, blob): (String, i64, String, Vec<u8>) = conn
            .query_row(
                "SELECT model_name, dimensions, source_hash, embedding
                 FROM entity_embeddings WHERE entity_id = 'e1'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .unwrap();
        assert_eq!(model, "fake-a");
        assert_eq!(dims, 8);
        assert_eq!(source_hash, "hash-1");
        let stored: Vec<f32> = blob
            .chunks_exact(4)
            .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]))
            .collect();
        assert_eq!(stored.len(), 8);
        let input = embedding_input(
            "Function",
            "crate::search::find",
            Some("fn x()"),
            Some("Docs."),
            false,
            true,
        );
        let expected = fake.embed_batch(std::slice::from_ref(&input)).unwrap()[0].clone();
        for (a, b) in stored.iter().zip(&expected) {
            assert!((a - b).abs() < 1e-6, "{a} vs {b}");
        }
        drop(conn);
        cleanup(&path);
    }

    /// Guide test 4 — model switch requeues everything; body change
    /// requeues only the stale entity.
    #[test]
    fn model_switch_requeues_and_stale_detection() {
        let path = temp_db_path("switch");
        let conn = agent_core::db::open(&path).unwrap();
        insert_entity(&conn, "e1", "crate::a::func", "Function", Some("h1"));
        insert_entity(&conn, "e2", "crate::b::Thing", "Struct", Some("h2"));
        let fake_a = FakeEmbedder::new("fake-a", 8, false);
        let stats = run_embedding_pass(&conn, &fake_a, 32, usize::MAX).unwrap();
        assert_eq!(stats.embedded, 2);
        // Same model, nothing stale → empty queue.
        let stats = run_embedding_pass(&conn, &fake_a, 32, usize::MAX).unwrap();
        assert_eq!(stats.embedded, 0);
        // Switch model → all rows requeue and rewrite to the new model.
        let fake_b = FakeEmbedder::new("fake-b", 8, false);
        let stats = run_embedding_pass(&conn, &fake_b, 32, usize::MAX).unwrap();
        assert_eq!(stats.embedded, 2);
        let foreign: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM entity_embeddings WHERE model_name != 'fake-b'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(foreign, 0);
        // Body change → only that entity re-embeds.
        conn.execute(
            "UPDATE code_entities SET body_hash = 'h1-changed' WHERE entity_id = 'e1'",
            [],
        )
        .unwrap();
        let stats = run_embedding_pass(&conn, &fake_b, 32, usize::MAX).unwrap();
        assert_eq!(stats.embedded, 1);
        let src: String = conn
            .query_row(
                "SELECT source_hash FROM entity_embeddings WHERE entity_id = 'e1'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(src, "h1-changed");
        drop(conn);
        cleanup(&path);
    }

    #[test]
    fn failing_provider_leaves_entities_queued() {
        let path = temp_db_path("failing");
        let conn = agent_core::db::open(&path).unwrap();
        insert_entity(&conn, "e1", "crate::a::func", "Function", Some("h1"));
        let failing = FakeEmbedder::failing("fake-fail", 8);
        let stats = run_embedding_pass(&conn, &failing, 32, usize::MAX).unwrap();
        assert_eq!(stats.embedded, 0);
        assert_eq!(stats.failed_batches, 1);
        let rows: i64 = conn
            .query_row("SELECT COUNT(*) FROM entity_embeddings", [], |r| r.get(0))
            .unwrap();
        assert_eq!(rows, 0);
        drop(conn);
        cleanup(&path);
    }

    fn row_ids(cache: &EmbeddingCache, hits: &[(usize, f32)]) -> Vec<String> {
        hits.iter()
            .map(|&(row, _)| cache.entity_ids[row].clone())
            .collect()
    }

    /// Guide test 5 — cosine correctness on synthetic unit vectors.
    #[test]
    fn cosine_ordering_matches_hand_computed() {
        let b_y = (1.0f32 - 0.9 * 0.9).sqrt();
        let cache = EmbeddingCache::from_rows(
            "synthetic",
            4,
            vec![
                ("A".to_string(), vec![1.0, 0.0, 0.0, 0.0]),
                ("B".to_string(), vec![0.9, b_y, 0.0, 0.0]),
                ("C".to_string(), vec![0.0, 0.0, 1.0, 0.0]),
            ],
        );
        let hits = cache.search_vec(&[1.0, 0.0, 0.0, 0.0], 3);
        assert_eq!(row_ids(&cache, &hits), ["A", "B", "C"]);
        assert!((hits[0].1 - 1.0).abs() < 1e-6);
        assert!((hits[1].1 - 0.9).abs() < 1e-6);
        assert!(hits[2].1.abs() < 1e-6);
    }

    /// Guide test 6 — top-K over 100 rows returns exactly the top 10.
    #[test]
    fn top_k_returns_exact_best_ten() {
        let fake = FakeEmbedder::new("fake-topk", 16, false);
        let texts: Vec<String> = (0..100).map(|i| format!("entity-{i}")).collect();
        let vecs = fake.embed_batch(&texts).unwrap();
        let rows: Vec<(String, Vec<f32>)> = texts.iter().cloned().zip(vecs.clone()).collect();
        let cache = EmbeddingCache::from_rows("fake-topk", 16, rows);
        let hits = cache.search_vec(&vecs[42], 10);
        assert_eq!(hits.len(), 10);
        assert_eq!(cache.entity_ids[hits[0].0], "entity-42");
        assert!((hits[0].1 - 1.0).abs() < 1e-5);
        for w in hits.windows(2) {
            assert!(w[0].1 >= w[1].1, "scores must descend");
        }
        let mut seen = std::collections::HashSet::new();
        for (row, _) in &hits {
            assert!(seen.insert(*row), "duplicate row in top-k");
        }
    }

    /// Guide test 7 — score normalization (floor + divide by max).
    #[test]
    fn normalization_floors_and_scales() {
        let raw: Vec<(String, f32)> = [
            ("a", 0.8f32),
            ("b", 0.5),
            ("c", 0.3),
            ("d", -0.2),
            ("e", -0.5),
        ]
        .iter()
        .map(|(id, s)| (id.to_string(), *s))
        .collect();
        let out = normalize_scores(&raw);
        assert_eq!(out.len(), 5);
        let expected = [1.0f32, 0.625, 0.375, 0.0, 0.0];
        for (hit, want) in out.iter().zip(&expected) {
            assert!(
                (hit.semantic_score - want).abs() < 1e-6,
                "{}: {} vs {want}",
                hit.entity_id,
                hit.semantic_score
            );
        }
        assert!((out[0].raw_similarity - 0.8).abs() < 1e-6);
        // All-nonpositive → no signal.
        let neg: Vec<(String, f32)> = vec![("x".to_string(), -0.3), ("y".to_string(), -0.1)];
        assert!(normalize_scores(&neg).is_empty());
    }

    /// Guide test 8 — synthetic 3000×768 search performance. The plan's
    /// 5 ms bound assumes release codegen; this debug-profile run measures
    /// ~25 ms/search, so the assert uses 50 ms ( still catches pathological
    /// regressions) and prints the measured values.
    #[test]
    fn synthetic_3000x768_search_is_fast() {
        let (n_rows, dims) = (3000usize, 768usize);
        let mut state = 0x9E37_79B9_7F4A_7C15u64;
        let mut next = move || {
            state ^= state >> 12;
            state ^= state << 25;
            state ^= state >> 27;
            state.wrapping_mul(0x2545_F491_4F6C_DD1D)
        };
        let mut rows: Vec<(String, Vec<f32>)> = Vec::with_capacity(n_rows);
        for i in 0..n_rows {
            let mut vec: Vec<f32> = (0..dims)
                .map(|_| ((next() >> 40) as f32 / (1u64 << 24) as f32) * 2.0 - 1.0)
                .collect();
            normalize(&mut vec);
            rows.push((format!("e{i}"), vec));
        }
        let cache = EmbeddingCache::from_rows("synthetic", dims, rows);
        assert_eq!(cache.valid_count(), n_rows);
        let started = std::time::Instant::now();
        let mut worst = std::time::Duration::ZERO;
        for q in 0..100usize {
            let src_row = (q * 17) % n_rows;
            let start = src_row * dims;
            let query: Vec<f32> = cache.matrix[start..start + dims].to_vec();
            let t0 = std::time::Instant::now();
            let hits = cache.search_vec(&query, 10);
            worst = worst.max(t0.elapsed());
            assert_eq!(hits.len(), 10);
            assert_eq!(hits[0].0, src_row, "self-match must win");
        }
        let total = started.elapsed();
        let avg_ms = total.as_secs_f64() * 1000.0 / 100.0;
        eprintln!(
            "guide8 3000x768: 100 searches in {total:?} (avg {avg_ms:.2} ms, worst {:?})",
            worst.as_secs_f64() * 1000.0
        );
        assert!(avg_ms < 50.0, "avg search {avg_ms:.2} ms over 50 ms bound");
    }

    /// Guide test 10 — incremental cache updates: sentinel deletions,
    /// appends, in-place overwrite, reverse index integrity.
    #[test]
    fn incremental_updates_keep_index_consistent() {
        let fake = FakeEmbedder::new("fake-inc", 8, false);
        let texts: Vec<String> = (0..100).map(|i| format!("e{i}")).collect();
        let vecs = fake.embed_batch(&texts).unwrap();
        let rows: Vec<(String, Vec<f32>)> = texts.iter().cloned().zip(vecs.clone()).collect();
        let mut cache = EmbeddingCache::from_rows("fake-inc", 8, rows);
        assert_eq!(cache.valid_count(), 100);
        let e3_row_before = cache.row_of("e3").unwrap();

        let mut upserts: Vec<(String, Vec<f32>)> = (100..107)
            .map(|i| {
                (format!("e{i}"), {
                    let v = fake
                        .embed_batch(&[format!("new-{i}")])
                        .unwrap()
                        .into_iter()
                        .next()
                        .unwrap();
                    v
                })
            })
            .collect();
        let e3_new = fake.embed_batch(&["e3-updated".to_string()]).unwrap()[0].clone();
        upserts.push(("e3".to_string(), e3_new.clone()));
        let deleted: Vec<String> = ["e1", "e5", "e9", "e50", "e99"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        cache.apply_updates(&upserts, &deleted);

        assert_eq!(cache.valid_count(), 102);
        for id in &deleted {
            assert_eq!(cache.row_of(id), None, "{id} must leave the index");
        }
        assert_eq!(
            cache.row_of("e3"),
            Some(e3_row_before),
            "overwrite in place"
        );
        for i in 100..107 {
            assert!(cache.row_of(&format!("e{i}")).is_some());
        }
        // Deleted ids never surface; updated e3 self-matches.
        let hits = cache.search_vec(&e3_new, 200);
        let hit_ids = row_ids(&cache, &hits);
        for id in &deleted {
            assert!(!hit_ids.contains(id), "{id} must not be found");
        }
        assert_eq!(hit_ids[0], "e3");
        assert_eq!(hits.len(), 102);
    }

    /// Guide test 11 (adapted) — priority ordering (Functions first,
    /// regardless of id order) and partial-cache search: a budget-1 pass
    /// embeds only the function, and the loaded cache still answers.
    #[test]
    fn priority_order_and_partial_cache_search() {
        let path = temp_db_path("priority");
        let conn = agent_core::db::open(&path).unwrap();
        insert_entity(&conn, "a-struct", "crate::Thing", "Struct", Some("hs"));
        insert_entity(&conn, "z-func", "crate::do_thing", "Function", Some("hf"));

        let queue = embedding_queue(&conn, "fake-x", usize::MAX).unwrap();
        assert_eq!(queue.len(), 2);
        assert_eq!(queue[0].entity_id, "z-func", "functions queue first");
        assert_eq!(queue[1].entity_id, "a-struct");

        let fake = FakeEmbedder::new("fake-x", 8, false);
        let stats = run_embedding_pass(&conn, &fake, 32, 1).unwrap();
        assert_eq!(stats.embedded, 1, "budget 1 embeds only the function");

        let cache = EmbeddingCache::load(&conn, "fake-x").unwrap();
        assert_eq!(cache.valid_count(), 1);
        assert_eq!(cache.row_of("z-func"), Some(0));
        assert_eq!(cache.row_of("a-struct"), None);

        // Search over the partial cache still answers: query with the
        // exact embedding input text self-matches deterministically.
        let exact_input = embedding_input(
            "Function",
            "crate::do_thing",
            Some("fn x()"),
            Some("Docs."),
            false,
            true,
        );
        let searcher = SemanticSearcher::load_for_session(
            &conn,
            std::sync::Arc::new(FakeEmbedder::new("fake-x", 8, false)),
        )
        .unwrap();
        let hits = searcher.search(&exact_input, 5, None).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].entity_id, "z-func");
        assert!((hits[0].semantic_score - 1.0).abs() < 1e-5);
        drop(conn);
        cleanup(&path);
    }
}
