#![allow(clippy::unwrap_used, clippy::panic, clippy::expect_used, dead_code)]
//! Shared stub provider + temp-DB fixtures for sub-phase 2.6
//! embedding-client tests (guide tests 1–18, adapted).

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use agent_core::trace::{create_session, Tracer};
use agent_core::types::SessionId;
use knowledge::embed::{EmbedError, EmbeddingProvider};
use rusqlite::Connection;
use session::embedding::EmbeddingClient;

/// Deterministic pseudo-random vector derived from the text (xorshift
/// seeded by FNV-1a), so identical texts embed identically.
fn hash_vec(text: &str, dims: usize) -> Vec<f32> {
    let mut state: u64 = 0xcbf2_9ce4_8422_2325;
    for b in text.bytes() {
        state ^= u64::from(b);
        state = state.wrapping_mul(0x0000_0100_0000_01b3);
    }
    (0..dims)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            ((state % 2000) as f32 / 1000.0) - 1.0
        })
        .collect()
}

/// Test [`EmbeddingProvider`]: per-needle preset vectors (first needle
/// contained in the text wins; empty needle matches everything),
/// hash-vector fallback, per-batch recording, optional prompt-token
/// reporting and per-batch sleep.
pub struct StubProvider {
    name: String,
    dims: usize,
    asymmetric: bool,
    needles: Vec<(String, Vec<f32>)>,
    prompt_tokens: u32,
    sleep: Duration,
    pub batches: Arc<Mutex<Vec<Vec<String>>>>,
}

impl StubProvider {
    pub fn new(name: impl Into<String>, dims: usize) -> Self {
        Self {
            name: name.into(),
            dims,
            asymmetric: false,
            needles: Vec::new(),
            prompt_tokens: 0,
            sleep: Duration::ZERO,
            batches: Arc::new(Mutex::new(Vec::new())),
        }
    }

    pub fn asymmetric(mut self, asymmetric: bool) -> Self {
        self.asymmetric = asymmetric;
        self
    }

    pub fn with_prompt_tokens(mut self, tokens: u32) -> Self {
        self.prompt_tokens = tokens;
        self
    }

    pub fn with_sleep(mut self, sleep: Duration) -> Self {
        self.sleep = sleep;
        self
    }

    pub fn with_vector(mut self, needle: impl Into<String>, vec: Vec<f32>) -> Self {
        self.needles.push((needle.into(), vec));
        self
    }

    pub fn batch_sizes(&self) -> Vec<usize> {
        self.batches.lock().unwrap().iter().map(Vec::len).collect()
    }

    pub fn batch_texts(&self) -> Vec<Vec<String>> {
        self.batches.lock().unwrap().clone()
    }
}

impl EmbeddingProvider for StubProvider {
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
        if !self.sleep.is_zero() {
            std::thread::sleep(self.sleep);
        }
        self.batches.lock().unwrap().push(texts.to_vec());
        Ok(texts
            .iter()
            .map(|text| {
                self.needles
                    .iter()
                    .find(|(needle, _)| text.contains(needle.as_str()))
                    .map(|(_, vec)| vec.clone())
                    .unwrap_or_else(|| hash_vec(text, self.dims))
            })
            .collect())
    }

    fn last_prompt_tokens(&self) -> u32 {
        self.prompt_tokens
    }
}

/// Temp project DB (schema v18) with a real session row, following the
/// 2.3–2.5 test fixture pattern. Directories are left in the OS temp
/// dir, matching the precedent in the other session test files.
pub struct TestDb {
    pub dir: PathBuf,
    pub db_path: PathBuf,
    pub conn: Connection,
    pub session_id: SessionId,
}

pub fn temp_db(tag: &str) -> TestDb {
    let dir = std::env::temp_dir().join(format!("agent-embedding-{tag}-{}", uuid::Uuid::new_v4()));
    let db_path = dir.join("agent.db");
    let conn = agent_core::db::open(&db_path).unwrap();
    let config = agent_core::config::parse_str("").unwrap();
    let session = create_session(&conn, "embedding test task", &dir, &config).unwrap();
    TestDb {
        dir,
        db_path,
        conn,
        session_id: session.session_id,
    }
}

pub fn in_memory_tracer() -> Arc<Tracer> {
    Arc::new(Tracer::in_memory(SessionId::new(), None, None).unwrap())
}

/// Insert one `code_entities` row satisfying every NOT NULL column.
/// `qualified_name` is `crate::{name}` (matches real Rust indexing).
pub fn seed_entity(
    conn: &Connection,
    id: &str,
    name: &str,
    entity_type: &str,
    body_hash: &str,
    indexed_at: i64,
) {
    conn.execute(
        "INSERT INTO code_entities (entity_id, name, qualified_name, entity_type, \
         file_path, line_start, line_end, language, signature, body_hash, \
         is_public, indexed_at, git_commit) \
         VALUES (?1, ?2, ?3, ?4, 'src/lib.rs', 1, 2, 'rust', ?5, ?6, 1, ?7, 'test')",
        rusqlite::params![
            id,
            name,
            format!("crate::{name}"),
            entity_type,
            format!("fn {name}()"),
            body_hash,
            indexed_at
        ],
    )
    .unwrap();
}

pub fn f32s_to_blob(vec: &[f32]) -> Vec<u8> {
    let mut blob = Vec::with_capacity(vec.len() * 4);
    for v in vec {
        blob.extend_from_slice(&v.to_le_bytes());
    }
    blob
}

/// Insert one `entity_embeddings` row (LE f32 blob). Pass
/// `source_hash == body_hash` for a current embedding.
pub fn seed_embedding(
    conn: &Connection,
    entity_id: &str,
    model: &str,
    vec: &[f32],
    source_hash: &str,
) {
    conn.execute(
        "INSERT INTO entity_embeddings (entity_id, embedding, model_name, \
         created_at, dimensions, source_hash) VALUES (?1, ?2, ?3, 1, ?4, ?5)",
        rusqlite::params![
            entity_id,
            f32s_to_blob(vec),
            model,
            i64::try_from(vec.len()).unwrap(),
            source_hash
        ],
    )
    .unwrap();
}

/// Basis vector of length `dims` with 1.0 at `idx`.
pub fn unit(dims: usize, idx: usize) -> Vec<f32> {
    let mut v = vec![0.0; dims];
    v[idx] = 1.0;
    v
}

/// Map of entity_id → count for a `SELECT entity_id, COUNT(*) ...`
/// style assertion helper.
pub fn embedding_counts(conn: &Connection, model: &str) -> HashMap<String, i64> {
    let mut stmt = conn
        .prepare(
            "SELECT entity_id, COUNT(*) FROM entity_embeddings \
             WHERE model_name = ?1 GROUP BY entity_id",
        )
        .unwrap();
    let rows = stmt
        .query_map(rusqlite::params![model], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
        })
        .unwrap();
    rows.map(|r| r.unwrap()).collect()
}

pub fn approx(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-3
}

/// Build a client over a stub provider and refresh its cache from the
/// seeded DB rows.
pub fn refreshed_client(db: &TestDb, stub: StubProvider, batch_size: u32) -> Arc<EmbeddingClient> {
    let client = Arc::new(EmbeddingClient::with_provider(
        Arc::new(stub),
        in_memory_tracer(),
        batch_size,
    ));
    client.searcher().refresh(&db.conn).unwrap();
    client
}
